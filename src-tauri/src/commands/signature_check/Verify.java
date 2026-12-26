// Offline verifier for the detached CMS profile staged by the native PDF checker.
import java.io.IOException;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.interfaces.RSAPublicKey;
import java.security.cert.X509Certificate;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.HexFormat;
import java.util.List;

import org.bouncycastle.asn1.ASN1Encoding;
import org.bouncycastle.asn1.ASN1Null;
import org.bouncycastle.asn1.ASN1ObjectIdentifier;
import org.bouncycastle.asn1.ASN1Primitive;
import org.bouncycastle.asn1.ASN1Sequence;
import org.bouncycastle.asn1.ASN1Set;
import org.bouncycastle.asn1.cms.CMSObjectIdentifiers;
import org.bouncycastle.asn1.cms.ContentInfo;
import org.bouncycastle.asn1.cms.SignedData;
import org.bouncycastle.asn1.cms.SignerInfo;
import org.bouncycastle.asn1.nist.NISTObjectIdentifiers;
import org.bouncycastle.asn1.pkcs.PKCSObjectIdentifiers;
import org.bouncycastle.asn1.x509.AlgorithmIdentifier;
import org.bouncycastle.cert.X509CertificateHolder;
import org.bouncycastle.cert.jcajce.JcaX509CertificateConverter;
import org.bouncycastle.cms.CMSException;
import org.bouncycastle.cms.CMSSignedData;
import org.bouncycastle.cms.CMSSignerDigestMismatchException;
import org.bouncycastle.cms.CMSTypedData;
import org.bouncycastle.cms.SignerInformation;
import org.bouncycastle.cms.jcajce.JcaSimpleSignerInfoVerifierBuilder;
import org.bouncycastle.jce.provider.BouncyCastleProvider;
import org.bouncycastle.operator.OperatorCreationException;

class Verify {
    private static final String PROTOCOL = "900PDF-SIGNATURE-V1";
    private static final int MAX_REQUEST_BYTES = 1024;
    private static final int MAX_SIGNATURES = 8;
    private static final int MAX_CMS_BYTES = 1024 * 1024;
    private static final int MAX_CERTIFICATES = 8;
    private static final long MAX_PDF_BYTES = 128L * 1024 * 1024;
    private static final long MAX_VERIFIED_BYTES = 512L * 1024 * 1024;
    private static final BouncyCastleProvider BC = new BouncyCastleProvider();
    private static final Finding UNSUPPORTED = new Finding("unsupported", "unknown", "notChecked");

    public static void main(String[] args) {
        try {
            if (args.length != 0) {
                throw new IOException();
            }
            System.out.print(run());
        } catch (IOException | RuntimeException error) {
            System.exit(2);
        }
    }

    private static String run() throws IOException {
        var path = Path.of("source.pdf");
        if (!Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)) {
            throw new IOException();
        }
        try (var source = FileChannel.open(path, StandardOpenOption.READ, LinkOption.NOFOLLOW_LINKS)) {
            var size = source.size();
            if (size <= 0 || size > MAX_PDF_BYTES) {
                throw new IOException();
            }
            var request = request(size);
            var now = Instant.now();
            var report = new StringBuilder(PROTOCOL).append('\n');
            for (int index = 0; index < request.ranges().size(); index++) {
                var der = read(Path.of("signature-" + index + ".der"), MAX_CMS_BYTES);
                var content = new CoveredBytes(source, request.ranges().get(index));
                var result = verify(der, content, request.pin(), now);
                report.append(result.integrity()).append(' ')
                    .append(result.certificate()).append(' ')
                    .append(result.trust()).append('\n');
            }
            if (source.size() != size) {
                throw new IOException();
            }
            return report.toString();
        }
    }

    private static Request request(long size) throws IOException {
        var data = read(Path.of("request.txt"), MAX_REQUEST_BYTES);
        var lines = new String(data, StandardCharsets.US_ASCII).split("\n", -1);
        if (lines.length < 5 || !PROTOCOL.equals(lines[0]) || !lines[lines.length - 1].isEmpty()) {
            throw new IOException();
        }
        var pin = lines[1];
        if (!pin.equals("-") && !pin.matches("[a-f0-9]{64}")) {
            throw new IOException();
        }
        long count = positive(lines[2]);
        if (count > MAX_SIGNATURES || lines.length != count + 4) {
            throw new IOException();
        }
        var ranges = new ArrayList<Range>();
        long total = 0;
        for (int index = 0; index < count; index++) {
            var fields = lines[index + 3].split(" ", -1);
            if (fields.length != 3) {
                throw new IOException();
            }
            var range = new Range(positive(fields[0]), positive(fields[1]), positive(fields[2]));
            total += range.firstLength() + range.secondLength();
            if (range.firstLength() >= range.secondOffset()
                    || range.secondOffset() + range.secondLength() > size
                    || total > MAX_VERIFIED_BYTES) {
                throw new IOException();
            }
            ranges.add(range);
        }
        return new Request(pin.equals("-") ? null : HexFormat.of().parseHex(pin), ranges);
    }

    private static long positive(String field) throws IOException {
        if (!field.matches("[1-9][0-9]{0,8}")) {
            throw new IOException();
        }
        return Long.parseLong(field);
    }

    private static byte[] read(Path path, int limit) throws IOException {
        if (!Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)) {
            throw new IOException();
        }
        try (var input = Files.newInputStream(path, StandardOpenOption.READ, LinkOption.NOFOLLOW_LINKS)) {
            var bytes = input.readNBytes(limit + 1);
            if (bytes.length == 0 || bytes.length > limit) {
                throw new IOException();
            }
            return bytes;
        }
    }

    private static Finding verify(byte[] der, CoveredBytes bytes, byte[] pin, Instant now) {
        try {
            // Read one DER object. The native parser already removed the PDF's zero padding.
            var encoded = ASN1Primitive.fromByteArray(der);
            var info = ContentInfo.getInstance(encoded);
            if (!CMSObjectIdentifiers.signedData.equals(info.getContentType())) {
                return UNSUPPORTED;
            }
            var data = SignedData.getInstance(info.getContent());
            var certificates = data.getCertificates();
            var envelope = data.getEncapContentInfo();
            if (!CMSObjectIdentifiers.data.equals(envelope.getContentType())
                    || envelope.getContent() != null
                    || data.getCRLs() != null
                    || certificates == null || certificates.size() == 0
                    || certificates.size() > MAX_CERTIFICATES
                    || data.getSignerInfos().size() != 1
                    || data.getDigestAlgorithms().size() != 1
                    || !algorithm(AlgorithmIdentifier.getInstance(data.getDigestAlgorithms().getObjectAt(0)),
                        NISTObjectIdentifiers.id_sha256)
                    || !Arrays.equals(der, new ContentInfo(info.getContentType(), data).getEncoded(ASN1Encoding.DER))) {
                return UNSUPPORTED;
            }
            var rawSigner = data.getSignerInfos().getObjectAt(0);
            var signerInfo = SignerInfo.getInstance(rawSigner);
            var signerVersion = signerInfo.getSID().isTagged() ? 3 : 1;
            var signatureAlgorithm = signerInfo.getDigestEncryptionAlgorithm();
            if (!data.getVersion().hasValue(signerVersion) || !signerInfo.getVersion().hasValue(signerVersion)
                    || !algorithm(signerInfo.getDigestAlgorithm(), NISTObjectIdentifiers.id_sha256)
                    || !(algorithm(signatureAlgorithm, PKCSObjectIdentifiers.rsaEncryption)
                        || algorithm(signatureAlgorithm, PKCSObjectIdentifiers.sha256WithRSAEncryption))
                    || signerInfo.getUnauthenticatedAttributes() != null
                    || !ordinarySignedAttributes(signerInfo.getAuthenticatedAttributes())
                    || !Arrays.equals(rawSigner.toASN1Primitive().getEncoded(ASN1Encoding.DER),
                        signerInfo.getEncoded(ASN1Encoding.DER))) {
                return UNSUPPORTED;
            }
            for (var certificate : certificates) {
                if (!(certificate.toASN1Primitive() instanceof ASN1Sequence)) {
                    return UNSUPPORTED;
                }
            }

            var cms = new CMSSignedData(bytes, info);
            var signer = cms.getSignerInfos().getSigners().iterator().next();
            var matches = matchingCertificates(cms, signer);
            if (matches.size() != 1) {
                return UNSUPPORTED;
            }
            var holder = matches.iterator().next();
            if (!algorithm(holder.getSubjectPublicKeyInfo().getAlgorithm(), PKCSObjectIdentifiers.rsaEncryption)) {
                return UNSUPPORTED;
            }
            var certificate = new JcaX509CertificateConverter().setProvider(BC).getCertificate(holder);
            if (!(certificate.getPublicKey() instanceof RSAPublicKey key)) {
                return UNSUPPORTED;
            }
            int bits = key.getModulus().bitLength();
            if (bits < 2048 || bits > 8192) {
                return UNSUPPORTED;
            }
            var validity = validity(certificate, now);
            if (validity.equals("unknown")) {
                return UNSUPPORTED;
            }
            if (signer.getSignature().length != (bits + 7) / 8 || !validSignature(signer, key)) {
                return new Finding("invalid", validity, "notChecked");
            }
            var trust = "notChecked";
            if (pin != null) {
                var digest = MessageDigest.getInstance("SHA-256").digest(certificate.getEncoded());
                trust = MessageDigest.isEqual(pin, digest) ? "pinned" : "untrusted";
            }
            return new Finding("valid", validity, trust);
        } catch (IOException | CMSException | GeneralSecurityException | OperatorCreationException
                | RuntimeException | StackOverflowError error) {
            return UNSUPPORTED;
        }
    }

    private static boolean algorithm(AlgorithmIdentifier algorithm, ASN1ObjectIdentifier oid) {
        return oid.equals(algorithm.getAlgorithm())
            && (algorithm.getParameters() == null || algorithm.getParameters() instanceof ASN1Null);
    }

    private static boolean ordinarySignedAttributes(ASN1Set attributes) {
        if (attributes == null) {
            return true;
        }
        if (attributes.size() == 0 || attributes.size() > 16) {
            return false;
        }
        // The supported Adobe profile makes no signed certificate-reference claims.
        var table = new org.bouncycastle.asn1.cms.AttributeTable(attributes);
        return table.get(PKCSObjectIdentifiers.id_aa_signingCertificate) == null
            && table.get(PKCSObjectIdentifiers.id_aa_signingCertificateV2) == null;
    }

    // SignerId implements the selector for X.509 certificate holders in BC.
    @SuppressWarnings("unchecked")
    private static Collection<X509CertificateHolder> matchingCertificates(CMSSignedData cms, SignerInformation signer) {
        return cms.getCertificates().getMatches(signer.getSID());
    }

    private static boolean validSignature(SignerInformation signer, RSAPublicKey key)
            throws CMSException, OperatorCreationException {
        var verifier = new JcaSimpleSignerInfoVerifierBuilder().setProvider(BC).build(key);
        try {
            // Certificate dates are reported separately at the time of this check.
            return signer.verify(verifier);
        } catch (CMSSignerDigestMismatchException invalid) {
            return false;
        }
    }

    private static String validity(X509Certificate certificate, Instant now) {
        var first = certificate.getNotBefore().toInstant();
        var last = certificate.getNotAfter().toInstant();
        if (last.isBefore(first)) {
            return "unknown";
        }
        if (now.isBefore(first)) {
            return "notYetValid";
        }
        return now.isAfter(last) ? "expired" : "current";
    }

    private record Range(long firstLength, long secondOffset, long secondLength) {}
    private record Request(byte[] pin, List<Range> ranges) {}
    private record Finding(String integrity, String certificate, String trust) {}

    private record CoveredBytes(FileChannel source, Range range) implements CMSTypedData {
        @Override
        public ASN1ObjectIdentifier getContentType() {
            return CMSObjectIdentifiers.data;
        }

        @Override
        public Object getContent() {
            // The input is available only through the bounded streaming interface.
            return null;
        }

        @Override
        public void write(OutputStream destination) throws IOException {
            var buffer = ByteBuffer.allocate(64 * 1024);
            copy(destination, buffer, 0, range.firstLength());
            copy(destination, buffer, range.secondOffset(), range.secondLength());
        }

        private void copy(OutputStream destination, ByteBuffer buffer, long offset, long length) throws IOException {
            while (length > 0) {
                buffer.clear();
                buffer.limit((int) Math.min(length, buffer.capacity()));
                int count = source.read(buffer, offset);
                if (count <= 0) {
                    throw new IOException();
                }
                destination.write(buffer.array(), 0, count);
                offset += count;
                length -= count;
            }
        }
    }
}
