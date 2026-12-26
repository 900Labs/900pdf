import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.math.BigInteger;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.MessageDigest;
import java.time.Instant;
import java.time.temporal.ChronoUnit;
import java.util.ArrayList;
import java.util.Date;
import java.util.HexFormat;
import java.util.List;
import java.util.Locale;
import org.bouncycastle.asn1.DERSet;
import org.bouncycastle.asn1.cms.Attribute;
import org.bouncycastle.asn1.cms.AttributeTable;
import org.bouncycastle.asn1.cms.CMSAttributes;
import org.bouncycastle.asn1.cms.Time;
import org.bouncycastle.asn1.x500.X500Name;
import org.bouncycastle.cert.X509CertificateHolder;
import org.bouncycastle.cert.jcajce.JcaX509v3CertificateBuilder;
import org.bouncycastle.cms.CMSProcessableByteArray;
import org.bouncycastle.cms.CMSSignedDataGenerator;
import org.bouncycastle.cms.DefaultSignedAttributeTableGenerator;
import org.bouncycastle.cms.jcajce.JcaSignerInfoGeneratorBuilder;
import org.bouncycastle.operator.jcajce.JcaContentSignerBuilder;
import org.bouncycastle.operator.jcajce.JcaDigestCalculatorProviderBuilder;

/** Makes disposable signed PDFs for the native integration test. Keys exist only in this process. */
public final class SignFixture {
    private static final String PLAIN_TEXT = "Signature fixture text";
    private static final String FIRST_SAVE_PAGE = "Signed first page";
    private static final String SECOND_SAVE_PAGE = "Signed second page";
    private static final String RANGE_PLACEHOLDER = "0000000000 0000000000 0000000000 0000000000";
    private static final String CONTENTS_PLACEHOLDER = "0".repeat(8192);
    private static final X500Name SIGNER = new X500Name("CN=Synthetic Fixture Signer");
    private static final HexFormat HEX = HexFormat.of().withUpperCase();

    public static void main(String[] args) throws Exception {
        if (args.length != 1 && (args.length != 2 || !args[1].equals("save"))) {
            throw new IllegalArgumentException("Expected a synthetic fixture directory");
        }
        Path directory = Path.of(args[0]);
        Files.createDirectories(directory);

        Instant now = Instant.now();
        KeyPairGenerator keys = KeyPairGenerator.getInstance("RSA");
        keys.initialize(2048);
        KeyPair currentKey = keys.generateKeyPair();
        X509CertificateHolder current = certificate(currentKey, BigInteger.ONE,
                now.minus(2, ChronoUnit.DAYS), now.plus(2, ChronoUnit.DAYS));
        if (args.length == 2) {
            byte[] source = sign(document(FIRST_SAVE_PAGE, SECOND_SAVE_PAGE, true), currentKey, current, now);
            write(directory, "save-source", source);
            write(directory, "save-earlier-removed", appendRevision(source, 10, "",
                    new RevisionObject(1, "<< /Type /Catalog /Pages 2 0 R >>"),
                    new RevisionObject(3, page(4, false)), new RevisionObject(6, "null"), new RevisionObject(7, "null")));
            return;
        }

        write(directory, "unsigned", document(PLAIN_TEXT, null, false));
        byte[] intact = sign(document(PLAIN_TEXT, null, true), currentKey, current, now);
        write(directory, "valid", intact);
        write(directory, "earlier", appendRevision(intact, 9, " /Info 8 0 R",
                new RevisionObject(8, "<< /Title (Synthetic later revision) >>")));
        Files.writeString(directory.resolve("signature-signer.sha256"), HEX.formatHex(
                MessageDigest.getInstance("SHA-256").digest(current.getEncoded())) + "\n");

        byte[] modified = intact.clone();
        modified[find(modified, PLAIN_TEXT)] = 's';
        write(directory, "modified", modified);

        byte[] malformed = intact.clone();
        // A syntactically valid array whose excluded span is one byte too wide.
        int endOfFirstRange = find(malformed, "/ByteRange [") + "/ByteRange [".length() + 11;
        int length = Integer.parseInt(asciiString(malformed).substring(endOfFirstRange, endOfFirstRange + 10));
        replace(malformed, endOfFirstRange, decimal(length - 1));
        write(directory, "malformed", malformed);

        KeyPair expiredKey = keys.generateKeyPair();
        X509CertificateHolder expired = certificate(expiredKey, BigInteger.TWO,
                now.minus(30, ChronoUnit.DAYS), now.minus(2, ChronoUnit.DAYS));
        write(directory, "expired", sign(document(PLAIN_TEXT, null, true),
                expiredKey, expired, now.minus(5, ChronoUnit.DAYS)));
    }

    private static X509CertificateHolder certificate(
            KeyPair key, BigInteger serial, Instant from, Instant until) throws Exception {
        return new JcaX509v3CertificateBuilder(SIGNER, serial, Date.from(from), Date.from(until),
                SIGNER, key.getPublic()).build(new JcaContentSignerBuilder("SHA256withRSA").build(key.getPrivate()));
    }

    private static byte[] sign(byte[] document, KeyPair key, X509CertificateHolder certificate,
            Instant signingTime) throws Exception {
        int range = find(document, RANGE_PLACEHOLDER);
        int contents = find(document, "/Contents <") + "/Contents ".length();
        int afterContents = contents + CONTENTS_PLACEHOLDER.length() + 2;
        replace(document, range, String.join(" ", decimal(0), decimal(contents),
                decimal(afterContents), decimal(document.length - afterContents)));

        ByteArrayOutputStream covered = new ByteArrayOutputStream();
        covered.write(document, 0, contents);
        covered.write(document, afterContents, document.length - afterContents);
        CMSSignedDataGenerator cms = new CMSSignedDataGenerator();
        var digest = new JcaDigestCalculatorProviderBuilder().build();
        var signer = new JcaContentSignerBuilder("SHA256withRSA").build(key.getPrivate());
        var attributes = new AttributeTable(new DERSet(new Attribute(
                CMSAttributes.signingTime, new DERSet(new Time(Date.from(signingTime))))));
        cms.addCertificate(certificate);
        cms.addSignerInfoGenerator(new JcaSignerInfoGeneratorBuilder(digest)
                .setSignedAttributeGenerator(new DefaultSignedAttributeTableGenerator(attributes))
                .build(signer, certificate));
        String signature = HEX.formatHex(cms.generate(new CMSProcessableByteArray(covered.toByteArray()),
                false).toASN1Structure().getEncoded("DER"));
        if (signature.length() > CONTENTS_PLACEHOLDER.length()) {
            throw new IllegalStateException("Synthetic signature does not fit its allocated field");
        }
        replace(document, contents + 1, signature);
        return document;
    }

    private static byte[] document(String first, String second, boolean signed) {
        int secondPageId = signed ? 8 : 5;
        List<String> objects = new ArrayList<>(List.of(
                "<< /Type /Catalog /Pages 2 0 R" + (signed ? " /AcroForm 5 0 R" : "") + " >>",
                second == null ? "<< /Type /Pages /Kids [3 0 R] /Count 1 >>"
                        : "<< /Type /Pages /Kids [3 0 R " + secondPageId + " 0 R] /Count 2 >>",
                page(4, signed), textStream(first)));
        if (signed) {
            objects.add("<< /Fields [7 0 R] /SigFlags 3 >>");
            objects.add("<< /Type /Sig /Filter /Adobe.PPKLite /SubFilter /adbe.pkcs7.detached"
                    + " /ByteRange [" + RANGE_PLACEHOLDER + "] /Contents <" + CONTENTS_PLACEHOLDER + "> >>");
            objects.add("<< /Type /Annot /Subtype /Widget /FT /Sig /Rect [0 0 0 0] /P 3 0 R"
                    + " /T (SyntheticApprovalField) /V 6 0 R >>");
        }
        if (second != null) {
            objects.add(page(secondPageId + 1, false));
            objects.add(textStream(second));
        }
        StringBuilder pdf = new StringBuilder("%PDF-1.6\n");
        List<Integer> offsets = new ArrayList<>();
        for (String object : objects) {
            offsets.add(pdf.length());
            pdf.append(offsets.size()).append(" 0 obj\n").append(object).append("\nendobj\n");
        }
        int xref = pdf.length();
        pdf.append("xref\n0 ").append(objects.size() + 1).append("\n0000000000 65535 f \n");
        for (int offset : offsets) {
            pdf.append(decimal(offset)).append(" 00000 n \n");
        }
        pdf.append("trailer\n<< /Size ").append(objects.size() + 1).append(" /Root 1 0 R >>\nstartxref\n")
                .append(xref).append("\n%%EOF\n");
        return ascii(pdf.toString());
    }

    private static String page(int contentsId, boolean widget) {
        return "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 220] /Contents " + contentsId + " 0 R"
                + " /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >>"
                + (widget ? " /Annots [7 0 R]" : "") + " >>";
    }

    private static String textStream(String label) {
        String text = "BT /F1 14 Tf 40 170 Td (" + label + ") Tj ET\n";
        return "<< /Length " + text.length() + " >>\nstream\n" + text + "endstream";
    }

    private record RevisionObject(int id, String value) {}

    private static byte[] appendRevision(byte[] signed, int size, String trailerEntries, RevisionObject... entries) {
        String old = asciiString(signed);
        int xrefStart = old.lastIndexOf("startxref\n") + "startxref\n".length();
        int previous = Integer.parseInt(old.substring(xrefStart, old.indexOf('\n', xrefStart)));
        StringBuilder pdf = new StringBuilder(old);
        List<Integer> offsets = new ArrayList<>();
        for (RevisionObject entry : entries) {
            offsets.add(pdf.length());
            pdf.append(entry.id()).append(" 0 obj\n").append(entry.value()).append("\nendobj\n");
        }
        int xref = pdf.length();
        pdf.append("xref\n");
        for (int i = 0; i < entries.length; i++) {
            pdf.append(entries[i].id()).append(" 1\n").append(decimal(offsets.get(i))).append(" 00000 n \n");
        }
        pdf.append("trailer\n<< /Size ").append(size).append(" /Root 1 0 R").append(trailerEntries)
                .append(" /Prev ").append(previous).append(" >>\nstartxref\n").append(xref).append("\n%%EOF\n");
        return ascii(pdf.toString());
    }

    private static void write(Path directory, String name, byte[] pdf) throws IOException {
        Files.write(directory.resolve("signature-" + name + ".pdf"), pdf);
    }

    private static int find(byte[] content, String token) {
        int index = asciiString(content).indexOf(token);
        if (index < 0) {
            throw new IllegalStateException("Synthetic fixture token is missing");
        }
        return index;
    }

    private static void replace(byte[] bytes, int offset, String value) {
        byte[] data = ascii(value);
        System.arraycopy(data, 0, bytes, offset, data.length);
    }

    private static String decimal(int value) {
        return String.format(Locale.ROOT, "%010d", value);
    }

    private static byte[] ascii(String value) {
        return value.getBytes(StandardCharsets.US_ASCII);
    }

    private static String asciiString(byte[] value) {
        return new String(value, StandardCharsets.US_ASCII);
    }
}
