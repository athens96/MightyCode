#!/usr/bin/env python3
"""Brings this site's nginx file up to date in place (MC-512). Run by `scripts/deploy-web.sh setup` and `site`.

The site file is placed only the first time and certbot edits it afterwards, so later changes to
auth/deploy/vm/nginx-site.conf reach the server only through this script. It changes only the one file it is given,
never nginx.conf or other sites on the shared VM, and running it again changes nothing:
- every server block, certbot's port-80 redirect too, gets `server_tokens off;` (no nginx version in answers);
- the block that proxies the account server answers a body over client_max_body_size with JSON, as the account
  server's own 413 does, instead of nginx's HTML page.

Usage: nginx-site-patch.py SITE_FILE SNIPPET_NAME   (prints "changed" or "unchanged")
"""
import re
import sys

TOO_LARGE = "@mighty_too_large"


def blocks(text):
    """(name, open, close) for each top-level block: the offsets of its braces. Quotes and comments are skipped."""
    out, depth, quote, comment, escaped, start = [], 0, None, False, False, 0
    for i, c in enumerate(text):
        if comment:
            comment = c != "\n"
        elif quote:
            if escaped:
                escaped = False
            elif c == "\\":
                escaped = True
            elif c == quote:
                quote = None
        elif c == "#":
            comment = True
        elif c in "\"'":
            quote = c
        elif c == "{":
            if depth == 0:
                start = i
            depth += 1
        elif c == "}":
            depth -= 1
            if depth < 0:
                raise ValueError("unbalanced braces")
            if depth == 0:
                name = re.search(r"([A-Za-z_]+)[^;{}]*$", code(text[:start]))
                out.append((name.group(1) if name else "", start, i))
    if depth or quote:
        raise ValueError("unbalanced braces or quotes")
    return out


def code(text):
    """The text without comments, to look for directives."""
    return re.sub(r"#[^\n]*", "", text)


def patch(text, snippet):
    servers = [(o, c) for name, o, c in blocks(text) if name == "server"]
    if not servers:
        raise ValueError("no server block")
    edits = []
    for o, c in servers:
        body = code(text[o:c])
        if not re.search(r"\bserver_tokens\s", body):
            edits.append((o + 1, "\n    server_tokens off;"))
    if TOO_LARGE not in text:
        api = [(o, c) for o, c in servers if "proxy_pass http://127.0.0.1:" in code(text[o:c])]
        if len(api) != 1:
            raise ValueError("expected one server block that proxies the account server, found %d" % len(api))
        o, c = api[0]
        edits.append(
            (
                c,
                "    # A body over client_max_body_size gets JSON, like the account server's own 413 (MC-512).\n"
                "    error_page 413 %s;\n"
                "    location %s {\n"
                "        include snippets/%s.conf;\n"
                '        add_header Cache-Control "no-store" always;\n'
                "        default_type application/json;\n"
                "        return 413 '{\"error\":413}';\n"
                "    }\n" % (TOO_LARGE, TOO_LARGE, snippet),
            )
        )
    for at, insert in sorted(edits, reverse=True):
        text = text[:at] + insert + text[at:]
    return text


def main(path, snippet):
    if not re.fullmatch(r"[a-z0-9-]+", snippet):
        raise ValueError("snippet name")
    with open(path, encoding="utf-8") as f:
        before = f.read()
    after = patch(before, snippet)
    if after == before:
        print("unchanged")
        return
    with open(path, "w", encoding="utf-8") as f:
        f.write(after)
    print("changed")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__.strip().splitlines()[-1])
    main(sys.argv[1], sys.argv[2])
