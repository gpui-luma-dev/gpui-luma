"""Check internal links, anchors and navigation before publishing the documentation site."""

from html.parser import HTMLParser
from pathlib import Path
import re
import sys
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1] / "pages"
SITE = "https://gpui-luma.dev/"
# Pages that are deliberately absent from the sidebar.
UNLISTED = {"404.html"}


class Links(HTMLParser):
    def __init__(self):
        super().__init__()
        self.links = []
        self.ids = set()

    def handle_starttag(self, tag, attrs):
        values = dict(attrs)
        if values.get("id"):
            self.ids.add(values["id"])
        # `<base>` only sets how a page resolves links.
        if tag == "base":
            return
        self.links += [values[name] for name in ("href", "src") if values.get(name)]
        # Link previews name files on the published site by absolute URL.
        if tag == "meta" and (values.get("content") or "").startswith(SITE):
            self.links.append("/" + values["content"].removeprefix(SITE))


def parse(page):
    parser = Links()
    parser.feed(page.read_text(encoding="utf-8"))
    return parser


def check_links(root):
    root = root.resolve()
    pages = {page: parse(page) for page in sorted(root.rglob("*.html"))}
    if not pages:
        return [f"No HTML pages found in {root}"]
    errors = []
    for page, parsed in pages.items():
        for link in parsed.links:
            url = urlsplit(link)
            if url.scheme or url.netloc:
                continue
            path = unquote(url.path)
            if not path:
                target = page
            elif path.startswith("/"):
                target = root / path.lstrip("/")
            else:
                target = page.parent / path
            target = target.resolve()
            if target.is_dir():
                target /= "index.html"
            name = page.relative_to(root).as_posix()
            if not target.is_file():
                errors.append(f"{name}: broken link {link}")
            elif url.fragment and target in pages and unquote(url.fragment) not in pages[target].ids:
                errors.append(f"{name}: missing anchor {link}")
    return errors


def check_navigation(root):
    navigation = root / "navigation.js"
    if not navigation.is_file():
        return [f"No navigation.js in {root}"]
    listed = re.findall(r"href: '([^']+)'", navigation.read_text(encoding="utf-8"))
    pages = {page.name for page in root.glob("*.html")}
    errors = [f"navigation.js: missing page {name}" for name in sorted(set(listed) - pages)]
    errors += [f"navigation.js: {name} is listed twice" for name in sorted({n for n in listed if listed.count(n) > 1})]
    errors += [f"{name}: not listed in navigation.js" for name in sorted(pages - set(listed) - UNLISTED)]
    return errors


if __name__ == "__main__":
    errors = check_links(ROOT) + check_navigation(ROOT)
    if errors:
        print("\n".join(errors), file=sys.stderr)
        sys.exit(1)
    print("All local links, anchors and navigation entries resolve.")
