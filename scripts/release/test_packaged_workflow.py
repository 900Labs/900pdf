import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import smoke_packaged_workflow as workflow


class PackagedWorkflowTests(unittest.TestCase):
    def test_synthetic_source_has_112_distinct_pages(self):
        pdf = workflow.numbered_pdf()
        self.assertEqual(pdf.count(b"/Type /Page "), 112)
        for number in range(1, 113):
            self.assertEqual(pdf.count(f"(SHEET-{number:03d})".encode()), 1)

    def simulate(self, fault=None):
        with tempfile.TemporaryDirectory() as directory:
            profile = Path(directory).resolve()
            launcher = profile / "launcher"
            reader = str(profile / "pdftotext")
            source = profile / "numbered.pdf"
            first, second = profile / "numbered_part_1.pdf", profile / "numbered_part_2.pdf"
            copy = profile / "reordered.pdf"
            text = profile / "reopened.txt"
            expected = [f"SHEET-{n:03d}" for n in (*range(57, 113), *range(1, 57))]
            stages = []

            def run(args, **options):
                self.assertEqual(options["cwd"], profile)
                self.assertEqual(options["env"]["HOME"], str(profile))
                self.assertLessEqual(options["timeout"], 60)
                if args[0] == reader:
                    stages.append("reader")
                    self.assertEqual(args[-2:], [copy, "-"])
                    pages = expected.copy()
                    if fault == "flat":
                        pages = ["\n".join(pages)]
                    if fault == "blank":
                        pages.insert(1, "")
                    if fault == "swapped":
                        pages[55], pages[56] = pages[56], pages[55]
                    return subprocess.CompletedProcess(args, int(fault == "reader"), ("\f".join(pages) + "\f").encode())

                self.assertEqual(args, [launcher, "batch", "--plan", profile / "batch plan.json", "--json"])
                jobs = json.loads(args[3].read_text(encoding="utf-8"))["jobs"]
                stage = jobs[0]["id"]
                stages.append(stage)
                operation = jobs[0]["operation"]
                results = [{"id": job["id"], "status": "succeeded"} for job in jobs]
                outputs = []
                if stage == "split":
                    self.assertEqual(operation["ranges"], [{"start": 0, "end": 55}, {"start": 56, "end": 111}])
                    self.assertEqual(jobs[1]["operation"]["paths"], [str(second), str(first)])
                    outputs = [str(first), str(second), str(copy)]
                    for path in (first, second, copy):
                        if fault != "missing" or path != second:
                            path.write_bytes(b"%PDF-1.4\nsample\n%%EOF")
                    if fault == "source":
                        source.write_bytes(copy.read_bytes())
                    if fault == "unreported":
                        outputs.pop()
                elif stage == "reopen":
                    self.assertEqual(operation["inputPath"], str(copy))
                    outputs = [str(text)]
                    lines = expected.copy()
                    if fault == "duplicate":
                        lines[40] = lines[41]
                    if fault == "truncated":
                        lines.pop()
                    if fault != "no text":
                        text.write_text("\n\n".join(lines), encoding="utf-8")
                else:
                    self.assertEqual(stage, "collision")
                    self.assertEqual(operation["ranges"], [{"start": 111, "end": 111}])
                    error = f"Invalid input: Split output already exists: '{first}'"
                    if fault == "overwrite":
                        first.write_bytes(b"%PDF-1.4\nchanged\n%%EOF")
                    results[0].update(kind="split", status="failed", outputPaths=[],
                                      message="Other error" if fault == "wrong reason" else error)
                failed = int(stage == "collision")
                report = {"jobs": results, "outputPaths": outputs, "failed": failed}
                return subprocess.CompletedProcess(args, 0 if fault == "wrong exit" else failed, json.dumps(report))

            with patch.object(workflow.shutil, "which", return_value=reader), \
                    patch.object(workflow.subprocess, "run", side_effect=run):
                workflow.probe(launcher, profile)
            self.assertEqual(stages, ["split", "reopen", "reader", "collision"])

    def test_installed_sequence(self):
        self.simulate()

    def test_missing_outputs_modified_inputs_and_wrong_markers_fail(self):
        for fault in ("missing", "unreported", "source", "no text", "duplicate", "truncated"):
            with self.subTest(fault=fault), self.assertRaises(workflow.WorkflowError):
                self.simulate(fault)

    def test_independent_reader_must_confirm_every_page_boundary(self):
        for fault in ("reader", "flat", "blank", "swapped"):
            with self.subTest(fault=fault), self.assertRaisesRegex(workflow.WorkflowError, "Poppler"):
                self.simulate(fault)

    def test_rejection_requires_specific_failure_and_preserved_content(self):
        for fault in ("wrong reason", "wrong exit", "overwrite"):
            with self.subTest(fault=fault), self.assertRaises(workflow.WorkflowError):
                self.simulate(fault)
