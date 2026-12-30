"""Prepare a self-contained image context, authorizing only the inline scripts emitted by Trunk."""
from base64 import b64encode
from hashlib import sha256
from html.parser import HTMLParser
from pathlib import Path


class ScriptDigests(HTMLParser):
    inline = False

    def __init__(self):
        super().__init__()
        self.hashes = set()

    def handle_starttag(self, tag, attrs):
        if tag == "script":
            self.inline = "src" not in dict(attrs)

    def handle_endtag(self, tag):
        if tag == "script":
            self.inline = False

    def handle_data(self, data):
        if self.inline:
            digest = b64encode(sha256(data.encode()).digest()).decode("ascii")
            self.hashes.add(f"'sha256-{digest}'")


root = Path(__file__).resolve().parent
bundle = root.parent / ".local" / "web-image"
html = (bundle / "site" / "index.html").read_text()
if "TrunkApplicationStarted" not in html or "TrunkReconnect" in html:
    raise SystemExit("Expected a compiled, non-serving Trunk bundle.")
scripts = ScriptDigests()
scripts.feed(html)
scripts.close()
template = (root / "Caddyfile").read_text()
(bundle / "Caddyfile").write_text(
    template.replace("__BOOT_SCRIPT_HASHES__", " ".join(sorted(scripts.hashes)))
)
