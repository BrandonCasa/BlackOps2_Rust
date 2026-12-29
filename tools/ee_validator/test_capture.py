import base64
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock

from routes import capture, ValidationFailure


class Capture(unittest.TestCase):
    def test_a_partial_screenshot_cannot_prove_a_checkpoint(self):
        image = base64.b64decode(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8A"
            "AQUBAScY42YAAAAASUVORK5CYII="
        )
        with tempfile.TemporaryDirectory() as root:
            client = Mock(report=Path(root))
            client.send.return_value = {"after": {"width": 1, "height": 1}}
            path = client.report / "test.png"
            path.write_bytes(image)
            self.assertEqual(capture(client, "test")["width"], 1)
            path.write_bytes(image[:-1])
            with self.assertRaises(ValidationFailure):
                capture(client, "test")

    def test_missing_capture_fails_with_the_report_path(self):
        with tempfile.TemporaryDirectory() as root:
            client = Mock(report=Path(root))
            client.send.return_value = {"after": {"width": 1, "height": 1}}
            with self.assertRaisesRegex(ValidationFailure, "gone.png"):
                capture(client, "gone")
