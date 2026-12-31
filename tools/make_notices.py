"""THIRD-PARTY-LICENSES.txt: the licence texts of every library that is linked into the program. python tools/make_notices.py"""
import collections, json, os, re, subprocess
T = "x86_64-pc-windows-msvc"; env = {**os.environ, "CARGO_TERM_COLOR": "never"}
run = lambda *a: subprocess.run(["cargo", *a], capture_output=True, text=True, encoding="utf8", env=env, check=True).stdout
used = {tuple(l.split()[:2]) for l in run("tree", "-e", "normal", "--prefix", "none", "--target", T, "--no-dedupe").splitlines() if l.strip()}
used = {(n, v.lstrip("v")) for n, v in used if n != "rustview"}
texts, none = collections.defaultdict(list), []
for p in json.loads(run("metadata", "--format-version", "1", "--filter-platform", T))["packages"]:
    if (p["name"], p["version"]) not in used: continue
    d = os.path.dirname(p["manifest_path"]); files = [f for f in sorted(os.listdir(d)) if re.match(r"(?i)(licen[cs]e|copying|notice|unlicense)", f) and os.path.isfile(os.path.join(d, f))]
    # one licence is enough where there is a choice, and MIT or BSD are the short ones
    short = [f for f in files if re.search(r"(?i)mit|bsd", f)] or files
    body = "\n\n".join(open(os.path.join(d, f), encoding="utf8", errors="replace").read().strip() for f in short[:2])
    head = f"{p['name']} {p['version']}  ({p['license'] or 'see below'})  {p['repository'] or ''}"
    if body: texts[body].append(head)
    else: none.append(head)
with open("THIRD-PARTY-LICENSES.txt", "w", encoding="utf8", newline="\n") as o:
    o.write("Libraries that are part of this program, and their licences. What was taken from other programs is in THIRD-PARTY-NOTICES.md.\n")
    for body, heads in sorted(texts.items(), key=lambda t: t[1][0].lower()): o.write("\n" + "=" * 100 + "\n" + "\n".join(sorted(heads)) + "\n" + "-" * 100 + "\n" + body + "\n")
    if none: o.write("\n" + "=" * 100 + "\nWithout a licence file of their own; the licence is the one named, its text is at the address:\n" + "\n".join(sorted(none)) + "\n")
print(len(used), "libraries,", len(texts), "texts,", len(none), "without a file:", ", ".join(h.split()[0] for h in none))
bad = [h for hs in list(texts.values()) + [none] for h in hs if re.search(r"\((?![^)]*\bOR\b)[^)]*(GPL|SSPL|BUSL)", h)]
print("licences that would bind this program:", bad or "none")
