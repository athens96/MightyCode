import contextlib
import importlib.util
import io
import pathlib
import re
import tempfile
import unittest

kit = pathlib.Path(__file__).parents[2] / "vm"
spec = importlib.util.spec_from_file_location("nginx_site_patch", kit / "nginx-site-patch.py")
site = importlib.util.module_from_spec(spec)
spec.loader.exec_module(site)

# The site file as it is on the VM before MC-512: the template of that time after `certbot --nginx --redirect`.
CERTBOT = """server {
    server_name mightycode.duckdns.org;
    root /opt/mighty-code/web/dist;
    server_tokens off;
    client_max_body_size 32k;

    location = / {
        include snippets/mighty-code-web.conf;
        add_header Cache-Control "no-store" always;
        try_files /index.html =404;
    }
    location ~ ^/(api/|healthz$) {
        include snippets/mighty-code-web.conf;
        proxy_pass http://127.0.0.1:5310;
        proxy_set_header X-Forwarded-For "";
    }
    location / {
        include snippets/mighty-code-web.conf;
        return 404;
    }

    listen 443 ssl; # managed by Certbot
    ssl_certificate /etc/letsencrypt/live/mightycode.duckdns.org/fullchain.pem; # managed by Certbot
    include /etc/letsencrypt/options-ssl-nginx.conf; # managed by Certbot
    # a { in a comment opens no block
}
server {
    if ($host = mightycode.duckdns.org) {
        return 301 https://$host$request_uri;
    } # managed by Certbot


    listen 80;
    server_name mightycode.duckdns.org;
    return 404; # managed by Certbot


}
"""


def servers(text):
    return [text[o : c + 1] for name, o, c in site.blocks(text) if name == "server"]


class SitePatch(unittest.TestCase):
    def test_hides_the_version_everywhere_and_answers_413_with_json_once(self):
        after = site.patch(CERTBOT, "mighty-code-web")
        blocks = servers(after)
        self.assertEqual(len(blocks), 2)
        for block in blocks:
            self.assertEqual(len(re.findall(r"^\s*server_tokens off;", block, re.M)), 1)
        self.assertIn("error_page 413 @mighty_too_large;", blocks[0])
        self.assertIn("include snippets/mighty-code-web.conf;", blocks[0].split("@mighty_too_large {")[1])
        self.assertIn("return 413 '{\"error\":413}';", blocks[0])
        self.assertNotIn("mighty_too_large", blocks[1])
        # Everything else is kept as it was, certbot's lines too.
        undone = re.sub(r"(server \{)\n    server_tokens off;|    # A body.*?\n    }\n", r"\1", after, flags=re.S)
        self.assertEqual(undone, CERTBOT)
        self.assertEqual(site.patch(after, "mighty-code-web"), after)

    def test_the_current_template_needs_no_change(self):
        template = (kit / "nginx-site.conf").read_text()
        self.assertEqual(site.patch(template, "mighty-code-web"), template)

    def test_refuses_files_it_does_not_understand(self):
        for text in ["", "server {", "server { listen 80; }\nserver { listen 81; }", "server { return 200 '}'; "]:
            with self.assertRaises(ValueError):
                site.patch(text, "mighty-code-web")

    def test_main_writes_only_when_something_changes(self):
        with tempfile.TemporaryDirectory() as folder:
            path = pathlib.Path(folder) / "site"
            path.write_text(CERTBOT)
            said = io.StringIO()
            with contextlib.redirect_stdout(said):
                site.main(str(path), "mighty-code-web")
                once = path.read_text()
                site.main(str(path), "mighty-code-web")
            self.assertNotEqual(once, CERTBOT)
            self.assertEqual(path.read_text(), once)
            self.assertEqual(said.getvalue().split(), ["changed", "unchanged"])
            with self.assertRaises(ValueError):
                site.main(str(path), "../other")


if __name__ == "__main__":
    unittest.main()
