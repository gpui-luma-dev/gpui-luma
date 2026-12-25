"""Link and navigation regressions for the documentation site."""

from pathlib import Path
import tempfile
import unittest

from check_site_links import check_links, check_navigation


class SiteLinksTests(unittest.TestCase):
    def test_resolving_links_anchors_and_navigation_pass(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "shot.png").write_bytes(b"image")
            (root / "index.html").write_text(
                '<meta content="https://gpui-luma.dev/shot.png"><section id="a"><a href="#a">A</a>'
                '<a href="other.html?v=1#b">B</a><a href="/">Home</a>'
                '<a href="https://example.com/missing">C</a></section>')
            (root / "other.html").write_text('<p id="b"></p>')
            (root / "404.html").write_text('<base href="/"><a href="index.html">Home</a>')
            (root / "navigation.js").write_text("{ href: 'index.html' }, { href: 'other.html' }")
            self.assertEqual(check_links(root), [])
            self.assertEqual(check_navigation(root), [])

    def test_broken_links_anchors_and_navigation_fail(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "index.html").write_text(
                '<a href="gone.html">A</a><a href="#gone">B</a>'
                '<meta content="https://gpui-luma.dev/gone.png">')
            (root / "orphan.html").write_text("")
            (root / "navigation.js").write_text(
                "{ href: 'index.html' }, { href: 'index.html' }, { href: 'gone.html' }")
            self.assertEqual(len(check_links(root)), 3)
            self.assertEqual(len(check_navigation(root)), 3)


if __name__ == "__main__":
    unittest.main()
