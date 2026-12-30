"""Offline checks for release identity, generated navigation and embedded previews."""
import copy
from html.parser import HTMLParser
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest
from unittest import mock
from urllib.parse import unquote, urlsplit
import xml.etree.ElementTree as ET
import build
from release_content import OPTIONAL_SUFFIXES, validate

REPO_ROOT = build.ROOT.parent

class Document(HTMLParser):
    def __init__(self):
        super().__init__(); self.ids=set(); self.refs=[]; self.elements=[]
    def handle_starttag(self, tag, attrs):
        attrs=dict(attrs)
        self.elements.append((tag, attrs))
        if 'id' in attrs:
            if attrs['id'] in self.ids: raise ValueError('Duplicate HTML id: '+attrs['id'])
            self.ids.add(attrs['id'])
        self.refs.extend(attrs[key] for key in ('href','src') if key in attrs)
        if 'srcset' in attrs: self.refs.extend(candidate.strip().split()[0] for candidate in attrs['srcset'].split(','))

class SiteTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temporary = tempfile.TemporaryDirectory(prefix="cor-website-test-")
        cls.addClassCleanup(temporary.cleanup)
        original_root, original_dist = build.ROOT, build.DIST
        cls.addClassCleanup(setattr, build, "ROOT", original_root)
        cls.addClassCleanup(setattr, build, "DIST", original_dist)
        build.ROOT = Path(temporary.name) / "website"
        build.DIST = build.ROOT / "dist"
        build.ROOT.mkdir()
        for name in ("_headers", "_redirects", "robots.txt"):
            shutil.copyfile(original_root/name, build.ROOT/name)
        icons = build.ROOT.parent / "resources/icons"
        icons.mkdir(parents=True)
        shutil.copyfile(REPO_ROOT/"resources/icons/app.png", icons/"app.png")
        for theme in ("light", "dark"):
            shutil.copyfile(REPO_ROOT/f"resources/icons/wordmark-{theme}.svg", icons/f"wordmark-{theme}.svg")
        shutil.copytree(REPO_ROOT/"resources/appearance", build.ROOT.parent/"resources/appearance")
        cls.data=json.loads((build.SRC/'content/releases.json').read_text(encoding='utf-8'))
        build.build()
    def test_current_snapshot(self):
        validate(self.data)

    def test_readme_downloads_and_counts_use_the_stable_snapshot(self):
        stable = self.data["downloads"]["stable"]
        tag = stable["tag"]
        repository = urlsplit(build.REPO_URL).path.lstrip("/")
        version = tag.removeprefix("v")
        packages = {f"Clash-of-Rust-{version}-{suffix}" for suffix in stable["sizes"]}
        for readme in ("README.md", "README.en.md"):
            with self.subTest(readme=readme):
                source = (REPO_ROOT / readme).read_text(encoding="utf-8")
                downloads = re.findall(
                    re.escape(f"{build.REPO_URL}/releases/download/") + r"([^/\s]+)/([^\s)]+)", source)
                counts = re.findall(
                    re.escape(f"https://img.shields.io/github/downloads/{repository}/")
                    + r"([^/\s]+)/([^?\s)]+)", source)
                self.assertCountEqual(downloads, [(tag, package) for package in packages])
                self.assertCountEqual(counts, [(tag, package) for package in packages])
                self.assertNotIn("fu021.shop", source)

    def test_home_benchmark_matches_the_release_and_readmes(self):
        memory = json.loads((build.SRC/"content/memory.json").read_text(encoding="utf-8"))
        self.assertEqual("v" + memory["version"], self.data["downloads"]["stable"]["tag"])
        source = f'{build.REPO_URL}/actions/runs/{memory["run"]}'
        details = (REPO_ROOT/"docs/memory-usage.md").read_text(encoding="utf-8").split("\n## Memory Usage\n")
        self.assertEqual(len(details), 2)
        for directory, readme_name, heading, section in (
            ("", "README.md", "内存占用", details[0]),
            ("en", "README.en.md", "Memory Usage", details[1]),
        ):
            with self.subTest(readme=readme_name):
                homepage = (build.DIST/directory/"index.html").read_text(encoding="utf-8")
                readme = (REPO_ROOT/readme_name).read_text(encoding="utf-8")
                summary = readme.split(f"\n## {heading}\n", 1)[1].split("\n## ", 1)[0]
                self.assertIn("(docs/memory-usage.md", summary)
                self.assertIn(f"{build.REPO_URL}/blob/main/docs/memory-usage.md#", homepage)
                for scenario in ("cli", "tray", "gui"):
                    self.assertIn(f'| {memory[scenario]["client"]} | {memory[scenario]["total"]} |', summary)
                memory_rows = re.findall(r"\| \d+\.\d+ \| (\d+\.\d+) \| (\d+\.\d+) \|", section)
                self.assertIn(source, section)
                self.assertIn(source, homepage)
                hero = re.search(r'<p class="hero-benefit">.*?</p>', homepage)[0]
                self.assertIn(f'<b>{memory["tray"]["client"]} MiB', hero)
                for scenario in ("cli", "tray", "gui", "tui", "tui-exit"):
                    client, total = memory[scenario]["client"], memory[scenario]["total"]
                    self.assertIn((client, total), memory_rows)
                    self.assertIn(f"<strong>{client}</strong> MiB", homepage)
                    self.assertIn(f"{total} MiB</p>", homepage)
                for scenario in ("hw-tray", "hw-small", "hw-max"):
                    client = memory[scenario]["client"]
                    self.assertIn(f"| {client} |", section)
                    self.assertIn(f"<strong>{client}</strong> MiB", homepage)
                for scenario in ("hw-small", "hw-max"):
                    ui, vram = memory[scenario]["ui"], memory[scenario]["vram"]
                    self.assertIn(f"| {ui} | {vram} |", section)
                    self.assertIn(f"{ui} MiB", homepage)
                    self.assertIn(f"{vram} MiB", homepage)
    def test_optional_packages_are_rendered_only_when_present(self):
        body = (build.SRC/'pages/en/download.html').read_text()
        for suffix in OPTIONAL_SUFFIXES:
            with self.subTest(suffix=suffix):
                snapshot = copy.deepcopy(self.data)
                sizes = snapshot['downloads']['stable']['sizes']
                sizes.pop(suffix, None)
                validate(snapshot)
                self.assertNotIn(suffix, build.render_downloads(body, snapshot))
                sizes[suffix] = 45 * 1048576
                validate(snapshot)
                rendered = build.render_downloads(body, snapshot)
                self.assertIn(suffix + '.sha256', rendered)
                self.assertIn('45.0 MiB', rendered)
                sizes[suffix] = 0
                with self.assertRaises(ValueError):
                    validate(snapshot)
    def test_tool_catalog_matches_the_shared_cli_and_both_languages(self):
        catalog = json.loads((build.SRC/'content/tools.json').read_text())
        core = (REPO_ROOT/'crates/client-core/src/detection/tools/mod.rs').read_text()
        commands = (REPO_ROOT/'apps/cli/src/args.rs').read_text()
        identifier_body = core.split("pub fn id(self)")[1].split("pub fn title(self)")[0]
        identifiers = re.findall(r'Self::\w+ => "([^"]+)"', identifier_body)
        listed = [tool['id'] for tool in catalog['tools']]
        version = re.search(r'^version = "([^"]+)"', (REPO_ROOT/'Cargo.toml').read_text(), re.M)[1]
        if self.data['downloads']['stable']['tag'] == f'v{version}':
            self.assertEqual(listed, identifiers)
        else:
            # The site describes the stable release, so tools added since then are not listed yet.
            self.assertEqual(listed, [tool for tool in identifiers if tool in listed])
        self.assertEqual({tool for row in catalog['symptoms'] for tool in row['tools']}, set(listed))
        for tool in catalog['tools']:
            self.assertIn('"network '+tool['id']+'"', commands)
            for lang in ('zh', 'en'):
                for field in ('name', 'short', 'checks', 'when', 'note'):
                    self.assertTrue(tool[lang][field].strip())
            for option in tool['options']:
                self.assertIn(option, catalog['options'])
            if not tool['arg']:
                self.assertFalse(build.tool_command(tool).endswith(' '))
    def test_inconsistent_release_data_rejected(self):
        for field in ('channel','translation','package','date','duplicate','series','highlight','known','prerelease',
                      'history-duplicate','history-translation','history-empty'):
            bad=copy.deepcopy(self.data)
            if field=='channel': bad['releases'][0]['channel']='invalid'
            if field=='translation': bad['releases'][0]['zh']['highlights']=[]
            if field=='package': bad['downloads']['stable']['sizes'].pop('android-arm64.apk')
            if field=='date': bad['downloads']['stable']['published']='2000-01-01T00:00:00Z'
            if field=='duplicate': bad['releases'].append(bad['releases'][0])
            if field=='series': bad['series']='0.6'
            if field=='highlight': bad['releases'][0]['en']['highlights'].pop()
            if field=='known': bad['releases'][0]['en'].pop('known')
            if field=='prerelease': bad['releases'][0]['version'] += '-test.1'
            if field=='history-duplicate': bad['history'].append(bad['history'][0])
            if field=='history-translation': bad['history'][0].pop('en')
            if field=='history-empty': bad['history'][0]['zh']['summary']=' '
            with self.subTest(field=field), self.assertRaises(ValueError): validate(bad)
    def test_navigation_and_assets(self):
        docs={}
        for path in build.DIST.rglob('*.html'):
            parser=Document();parser.feed(path.read_text(encoding='utf-8'));docs[path.resolve()]=parser
        self.assertEqual(len(docs), 2 * len(build.PAGES))
        for path,doc in docs.items():
            for ref in doc.refs:
                url=urlsplit(ref)
                if url.scheme or url.netloc: continue
                if url.path.startswith("/"):
                    self.assertFalse(url.path.endswith(".html"), ref)
                    target = build.DIST / unquote(url.path.lstrip("/"))
                    if not url.path.endswith("/"):
                        target = target.with_suffix(".html")
                else:
                    target=(path.parent/unquote(url.path)).resolve() if url.path else path
                if target.is_dir(): target/='index.html'
                if url.path and target in docs:
                    self.assertTrue(url.path.startswith("/"), ref)
                with self.subTest(page=path.name,ref=ref):
                    self.assertTrue(target.exists())
                    if url.fragment and target in docs:self.assertIn(unquote(url.fragment),docs[target].ids)
    def test_current_navigation_includes_versions_and_manuals(self):
        for language in ("", "en"):
            for name in build.PAGES:
                document = Document()
                source = (build.DIST/language/(name+".html")).read_text()
                document.feed(re.search(r"<header\b.*?</header>", source, flags=re.S)[0])
                current = [attrs["href"] for tag, attrs in document.elements
                           if tag == "a" and attrs.get("aria-current") == "page"]
                expected = "guide" if name in ("tui", "cli") else name
                if name != "index":
                    self.assertTrue(current)
                    self.assertEqual(set(current), {build.site_path(language or "zh", expected)})
                else:
                    self.assertFalse(current)
    def test_theme_assets_and_initialization(self):
        self.assertEqual((build.DIST/"assets/cat.png").read_bytes(),
                         (REPO_ROOT/"resources/icons/app.png").read_bytes())
        self.assertEqual((build.DIST/"assets/wordmark-dark.svg").read_bytes(),
                         (REPO_ROOT/"resources/icons/wordmark-dark.svg").read_bytes())
        for page in build.DIST.rglob("*.html"):
            source = page.read_text()
            document = Document()
            document.feed(source)
            self.assertTrue(any(tag == "button" and "data-theme-toggle" in attrs
                                for tag, attrs in document.elements))
            self.assertTrue(any(tag == "source" and "data-night" in attrs
                                for tag, attrs in document.elements))
            self.assertLess(source.index(f'{build.versioned("theme.js")}"></script>'), source.index('rel="stylesheet"'))
            for name in ("site.css", "site.js", "theme.js"):
                digest = hashlib.sha256((build.DIST/name).read_bytes()).hexdigest()[:10]
                self.assertEqual(re.findall(rf'(?:src|href)="(?:\.\./)?{re.escape(name)}(\?v=[0-9a-f]+)?"', source),
                                 [f"?v={digest}"], (page, name))
            if page.stem != "tui":
                self.assertIn("-night-small.webp", source)
        self.assertEqual((build.DIST/"theme.js").read_bytes(), (build.SRC/"theme.js").read_bytes())
    def test_sitemap_dates_follow_the_content_of_each_page(self):
        def commit(date, name, text):
            path = source / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
            git("add", "-A")
            git("commit", "-qm", name, environment={"GIT_COMMITTER_DATE": f"{date}T12:00:00Z"})

        def git(*arguments, cwd=None, environment=None):
            identity = {"GIT_AUTHOR_NAME": "Test", "GIT_AUTHOR_EMAIL": "test@example.com",
                        "GIT_COMMITTER_NAME": "Test", "GIT_COMMITTER_EMAIL": "test@example.com",
                        "GIT_CONFIG_GLOBAL": os.devnull}
            subprocess.run(["git", *arguments], cwd=cwd or source, check=True, capture_output=True,
                           env={**os.environ, **identity, **(environment or {})})

        def dates():
            return {urlsplit(entry[0].text).path: entry[1].text if len(entry) > 1 else None
                    for entry in ET.fromstring(build.render_sitemap())}

        with tempfile.TemporaryDirectory(prefix="cor-website-test-") as temporary:
            source = Path(temporary) / "origin"
            shutil.copytree(build.SRC, source, ignore=shutil.ignore_patterns("assets", "art"))
            git("init", "-q")
            commit("2026-01-01", "site.css", "one")
            commit("2026-01-02", "pages/zh/start.html", "start")
            commit("2026-01-03", "content/tools.json", "{}")
            commit("2026-01-04", "content/releases.json", "{}")
            commit("2026-01-05", "partials/en/memory.html", "memory")
            commit("2026-01-06", "site.css", "two")
            expected = {"/": "2026-01-04", "/start": "2026-01-02", "/tools": "2026-01-03",
                        "/guide": "2026-01-01", "/tui": "2026-01-01", "/cli": "2026-01-01",
                        "/download": "2026-01-04", "/releases": "2026-01-04",
                        "/en/": "2026-01-05", "/en/start": "2026-01-01", "/en/tools": "2026-01-03",
                        "/en/guide": "2026-01-01", "/en/tui": "2026-01-01", "/en/cli": "2026-01-01",
                        "/en/download": "2026-01-04", "/en/releases": "2026-01-04"}
            with mock.patch.object(build, "SRC", source):
                self.assertEqual(dates(), expected)
            shallow = Path(temporary) / "shallow"
            git("clone", "-q", "--depth", "1", source.as_uri(), str(shallow))
            with mock.patch.object(build, "SRC", shallow):
                self.assertEqual(dates(), expected, "a shallow build must fetch the history it dates pages from")
            offline = Path(temporary) / "offline"
            git("clone", "-q", "--depth", "1", source.as_uri(), str(offline))
            git("remote", "remove", "origin", cwd=offline)
            with mock.patch.object(build, "SRC", offline):
                self.assertEqual(set(dates().values()), {None}, "an unknown date must be left out")

    def test_deployment_metadata_and_content_policy(self):
        for name in ('_headers', '_redirects', 'robots.txt'):
            self.assertEqual((build.DIST/name).read_bytes(), (build.ROOT/name).read_bytes())
        rules = {}
        for block in (build.DIST/'_headers').read_text().strip().split('\n\n'):
            path, *lines = block.splitlines()
            rules[path] = dict(line.strip().split(': ', 1) for line in lines)
        self.assertNotIn('Cache-Control', rules['/*'], 'HTML must keep revalidating so new fingerprints are picked up')
        for name in ('site.css', 'site.js', 'theme.js'):
            self.assertEqual(rules[f'/{name}']['Cache-Control'], 'public, max-age=31536000, immutable')
        self.assertRegex(rules['/assets/*']['Cache-Control'], r'^public, max-age=\d+, stale-while-revalidate=\d+$')
        redirects = (build.DIST/'_redirects').read_text()
        self.assertIn('/features /guide 301', redirects)
        self.assertIn('/zh/:page /:page 301', redirects)
        self.assertIn(f'Sitemap: {build.SITE_URL}/sitemap.xml',
                      (build.DIST/'robots.txt').read_text())
        site_host = urlsplit(build.SITE_URL).netloc
        worker_config = (REPO_ROOT/'wrangler.toml').read_text(encoding='utf-8')
        self.assertIn(f'VISITOR_HOST = "{site_host}"', worker_config.splitlines())
        entries = ET.parse(build.DIST/'sitemap.xml').getroot()
        self.assertEqual(len(entries), 2 * len(build.PAGES))
        for entry in entries:
            self.assertRegex(entry[1].text, r'^\d{4}-\d{2}-\d{2}$')
        self.assertEqual({urlsplit(entry[0].text).path for entry in entries},
                         {prefix + ('' if name == 'index' else name)
                          for prefix in ('/', '/en/') for name in build.PAGES})
        for entry in entries:
            url = urlsplit(entry[0].text)
            self.assertEqual((url.scheme, url.netloc), ('https', site_host))
            path = build.DIST / url.path.lstrip('/')
            target = path/'index.html' if url.path.endswith('/') else path.with_suffix('.html')
            self.assertTrue(target.is_file(), url.path)
        for page in build.DIST.rglob('*.html'):
            source = page.read_text(encoding='utf-8')
            self.assertNotIn(' style=', source)
            self.assertNotIn('google-site-verification', source)
            self.assertNotIn('fu021.shop', source)
            lang = "en" if page.parent.name == "en" else "zh"
            path = build.site_path(lang, page.stem)
            self.assertIn(f'<link rel="canonical" href="{build.SITE_URL}{path}">', source)
            for hreflang, language in (("en", "en"), ("zh-CN", "zh"), ("x-default", "zh")):
                alternate = build.SITE_URL + build.site_path(language, page.stem)
                self.assertIn(f'<link rel="alternate" hreflang="{hreflang}" href="{alternate}">', source)
            self.assertIn('<meta property="og:site_name" content="Clash of Rust">', source)
            schema = re.findall(r'<script type="application/ld\+json">(.*?)</script>', source)
            if page.stem == "index":
                heading, lead = {
                    "en": ("Give every connection<br>a clear path.", "Clash of Rust is a native mihomo client."),
                    "zh": ("每一条连接，<br>都有清晰的去向。", "Clash of Rust 是一个原生的 mihomo 客户端。"),
                }[lang]
                self.assertIn(f"<h1>{heading}</h1>", source)
                self.assertIn(f'<p class="lead">{lead}', source)
                self.assertEqual(list(map(json.loads, schema)), [{
                    "@context": "https://schema.org", "@type": "WebSite",
                    "name": "Clash of Rust", "url": build.SITE_URL + "/",
                }])
            else:
                self.assertFalse(schema)
    def test_file_preview_links(self):
        page = '<a href="guide.html#gui">Guide</a>'
        document = build.layout("en", "index", "Title", "Description", page, self.data, file_links=True)
        self.assertIn(page, document)
        self.assertIn('href="../index.html"', document)
        self.assertIn('href="download.html"', document)
    def test_stable_downloads_work_without_javascript(self):
        stable = self.data['downloads']['stable']
        tag = stable['tag']
        for language in ('', 'en'):
            parser = Document()
            parser.feed((build.DIST/language/'download.html').read_text(encoding='utf-8'))
            downloads = [ref for ref in parser.refs if '/releases/download/' + tag + '/' in ref]
            self.assertEqual(len(downloads), 2 * len(stable['sizes']))
            for suffix in stable['sizes']:
                name = 'Clash-of-Rust-' + tag[1:] + '-' + suffix
                self.assertTrue(any(ref.endswith('/' + name) for ref in downloads))
                self.assertTrue(any(ref.endswith('/' + name + '.sha256') for ref in downloads))
            source = (build.DIST/language/'download.html').read_text(encoding='utf-8')
            self.assertIn('<b data-version>' + tag[1:] + '</b>', source)
            self.assertIn(build.REPO_URL + '/releases/tag/' + tag, parser.refs)
            self.assertFalse(any('data-channel' in attrs for _, attrs in parser.elements))
            self.assertNotIn('preview', parser.ids)
            self.assertIn(build.REPO_URL + '/releases/latest', parser.refs)
    def test_historical_summaries_are_available_in_both_languages(self):
        from html import escape
        for language, directory in (('zh', ''), ('en', 'en')):
            source = (build.DIST/directory/'releases.html').read_text(encoding='utf-8')
            document = Document()
            document.feed(source)
            self.assertEqual({identifier for identifier in document.ids if identifier.startswith('v')},
                             {'v'+release['version'] for release in self.data['releases'] + self.data['history']})
            for release in self.data['history']:
                self.assertIn(escape(release[language]['summary']), source)
                self.assertIn(build.REPO_URL + '/releases/tag/v' + release['version'], document.refs)
    def test_chinese_default_and_explicit_english_routes(self):
        for language, html_language in (('', 'zh-CN'), ('en', 'en')):
            for name in build.PAGES:
                source = (build.DIST/language/(name+'.html')).read_text()
                document = Document(); document.feed(source)
                self.assertIn(('html', {'lang': html_language}), document.elements)
                path = '' if name == 'index' else name
                prefix = '/en/' if language else '/'
                links = [attrs for tag, attrs in document.elements if tag == 'link']
                self.assertIn({'rel':'canonical','href':build.SITE_URL+prefix+path}, links)
                alternate = next(attrs for attrs in links if attrs.get('hreflang') == 'x-default')
                self.assertEqual(alternate['href'], build.SITE_URL+'/'+path)
                toggle = next(attrs for tag,attrs in document.elements if 'data-set-lang' in attrs)
                self.assertEqual(toggle['href'], build.site_path('zh' if language else 'en', name))
                self.assertNotIn('Illustrations were made', source)
                self.assertNotIn('插画为本站绘制', source)
        self.assertNotIn('navigator.language', (build.SRC/'site.js').read_text())
    def test_bilingual_structure_and_manual_commands_match(self):
        for name in build.PAGES:
            chinese = (build.DIST/(name+'.html')).read_text()
            english = (build.DIST/'en'/(name+'.html')).read_text()
            zh = Document(); zh.feed(chinese)
            en = Document(); en.feed(english)
            self.assertEqual(zh.ids, en.ids, name)
            if name in ('start', 'guide', 'tui', 'cli', 'tools'):
                commands = r'<pre class="term"[^>]*>(.*?)</pre>'
                self.assertEqual(re.findall(commands,chinese,re.S), re.findall(commands,english,re.S))
    def test_independent_manuals_and_legacy_anchors(self):
        self.assertTrue({'start', 'guide', 'tui', 'cli'} <= set(build.PAGES))
        legacy = {'gui', 'tui', 'cli', 'tui-first', 'tui-pages', 'tui-manage', 'first',
                  'subscriptions', 'modes', 'rules', 'android', 'checks', 'protection', 'updates', 'trouble'}
        for language in ('', 'en'):
            guide = (build.DIST/language/'guide.html').read_text()
            parser = Document(); parser.feed(guide)
            self.assertTrue(legacy <= parser.ids)
            self.assertNotIn('command-side', guide)
            self.assertNotIn('data-guide-panel', guide)
            for name in ('guide', 'tui', 'cli'):
                document = Document()
                document.feed((build.DIST/language/(name+'.html')).read_text())
                expected = {build.site_path(language or "zh", manual) for manual in ('guide', 'tui', 'cli')}
                manual_links = {attrs['href'] for tag, attrs in document.elements
                                if tag == 'a' and attrs.get('href') in expected}
                self.assertEqual(manual_links, expected)
                self.assertTrue(any(tag == 'details' and 'data-toc' in attrs for tag, attrs in document.elements))
    def test_all_pages_have_illustrations_and_exact_readme_wordmark(self):
        self.assertEqual((build.DIST/'assets/wordmark.svg').read_bytes(),
                         (REPO_ROOT/'resources/icons/wordmark-light.svg').read_bytes())
        for page in build.DIST.rglob('*.html'):
            document = Document(); document.feed(page.read_text())
            self.assertTrue(any(tag == 'img' and attrs.get('src', '').endswith('.webp')
                                and attrs.get('alt') for tag, attrs in document.elements), page.name)
            self.assertTrue(any(tag == 'img' and attrs.get('src', '').endswith('wordmark.svg')
                                for tag, attrs in document.elements), page.name)
        for language in ('', 'en'):
            home = (build.DIST/language/'index.html').read_text()
            self.assertNotIn('hero-narrow.webp', home)
            self.assertNotIn('data-demo-play', home)
    def test_postal_artwork_on_both_languages(self):
        banners = {'start': 'start', 'guide': 'manual', 'tui': 'terminal', 'cli': 'guide',
                   'tools': 'tools', 'download': 'station', 'releases': 'versions'}
        shared = REPO_ROOT / 'resources/appearance'
        for name in ('cat-winter.png', 'wordmark-winter.webp', 'winter-post.webp',
                     'winter-post-small.webp', 'winter-post-narrow.webp'):
            self.assertEqual((build.DIST/'assets'/name).read_bytes(), (shared/name).read_bytes())
        for name in banners.values():
            for size in ('', '-small'):
                asset = build.DIST/'assets'/f'winter-{name}{size}.webp'
                with asset.open('rb') as image:
                    header = image.read(12)
                self.assertEqual(header[:4] + header[8:], b'RIFFWEBP', asset.name)
                self.assertEqual(asset.read_bytes(), (shared/asset.name).read_bytes())
        for language in ('', 'en'):
            for page, name in banners.items():
                source = (build.DIST/language/f'{page}.html').read_text()
                self.assertRegex(source, rf'data-postal-source data-postal-narrow[^>]+winter-{name}-small\.webp')
                self.assertRegex(source, rf'data-postal-source[^>]+winter-{name}\.webp')
                self.assertIn('data-postal-alt=', source)
                self.assertNotIn('winter-app-', source)
            for page in ('index', 'download'):
                source = (build.DIST/language/f'{page}.html').read_text()
                self.assertRegex(source, r'(?s)class="ask".*?data-postal-source[^>]+cat-winter\.png')
            for page in build.PAGES:
                source = (build.DIST/language/f'{page}.html').read_text()
                self.assertEqual(len(re.findall(r'class="brand-wordmark"><source data-postal-source[^>]+wordmark-winter\.webp', source)), 2)

    def test_traceable_gui_and_real_terminal_captures(self):
        captures = json.loads((build.SRC/'content/screenshots.json').read_text())
        terminal = json.loads((build.SRC/'content/terminal.json').read_text())
        stable_version = self.data['downloads']['stable']['tag'].removeprefix('v')
        self.assertEqual(set(captures), {'zh', 'en'})
        self.assertEqual(set(terminal), {'zh', 'en'})
        source_commits = set()
        image_files = set()
        for language in ('zh', 'en'):
            self.assertEqual(set(captures[language]), set(build.CAPTURES))
            self.assertEqual(set(terminal[language]), {'home', 'network'})
            for record in [*captures[language].values(), *terminal[language].values()]:
                self.assertEqual(record['version'], stable_version, (language, record['version']))
                self.assertRegex(record['commit'], r'^[0-9a-f]{40}$')
                source_commits.add(record['commit'])
            for capture in captures[language].values():
                self.assertEqual(set(capture['files']), {'light', 'dark'})
                self.assertEqual(capture['source'], 'production-slint-preview')
                for filename in capture['files'].values():
                    self.assertNotIn(filename, image_files)
                    image_files.add(filename)
                    image = (build.SRC/'assets'/filename).read_bytes()
                    self.assertEqual((image[:4], image[8:16]), (b'RIFF', b'WEBPVP8L'), filename)
                    bits = int.from_bytes(image[21:25], 'little')
                    self.assertEqual(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1),
                                     (capture['width'], capture['height']))
            for frame in terminal[language].values():
                self.assertEqual(frame['source'], 'actual-cor-pty')
                text = '\n'.join(line['text'] for line in frame['lines'])
                self.assertIn('v' + frame['version'], text)
                self.assertIn('8 操作' if language == 'zh' else '8 Commands', text)
            for page in ('index', 'start', 'guide', 'tui', 'tools'):
                source = (build.DIST/('' if language == 'zh' else 'en')/(page+'.html')).read_text()
                self.assertIn(f'data-capture-language="{language}"', source)
                self.assertNotIn('winter-app-', source)
                self.assertEqual(set(re.findall(r'data-capture-version="([^"]+)"', source)), {stable_version})
                if page != 'guide':
                    self.assertIn('terminal-capture', source)
                    self.assertRegex(source, r'terminal-rule">[ ─]+</span>')
                self.assertNotIn('app-home-light.webp', source)
                self.assertNotRegex(source, r'assets/app-[\w-]+\.png')
            readme_name = 'README.md' if language == 'zh' else 'README.en.md'
            readme = (REPO_ROOT/readme_name).read_text(encoding='utf-8')
            for filename in captures[language]['home']['files'].values():
                self.assertIn(f'(website/src/assets/{filename})', readme)
            suffix = '' if language == 'zh' else '-en'
            terminal_image = f'docs/images/tui{suffix}-{stable_version}.png'
            self.assertIn(f'src="{terminal_image}"', readme)
            self.assertTrue((REPO_ROOT/terminal_image).is_file(), terminal_image)
        self.assertEqual(len(source_commits), 1)
        english_home = '\n'.join(line['text'] for line in terminal['en']['home']['lines'])
        english_manual = (build.DIST/'en/tui.html').read_text()
        english_start = (build.DIST/'en/start.html').read_text()
        for index, label in ((3, 'Subscriptions'), (6, 'Network'), (8, 'Commands')):
            self.assertIn(f'{index} {label}', english_home)
            self.assertIn(f'{index} · {label}', english_manual)
        self.assertIn('for Subscriptions', english_start)
        self.assertIn('Start backend and core', english_start)
        self.assertIn('Start backend and core', english_manual)
    def test_preview_embeds_assets(self):
        import export_preview
        with mock.patch.multiple(export_preview, ROOT=build.ROOT, DIST=build.DIST):
            export_preview.export()
        parser=Document();parser.feed((build.ROOT/'preview.html').read_text(encoding='utf-8'))
        self.assertEqual(parser.refs,[])
        source=(build.ROOT/'preview.html').read_text(encoding='utf-8')
        self.assertTrue('data:font/woff2;base64,' in source, 'Missing embedded WOFF2 font')
        self.assertTrue('data:image/webp;base64,' in source, 'Missing embedded WebP image')
        self.assertTrue('data:image/svg+xml;base64,' in source, 'Missing embedded README wordmark')

if __name__=='__main__':unittest.main()
