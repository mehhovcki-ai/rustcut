#!/usr/bin/env python3
"""The texts of the program and their translations.

  tools/lang.py wrap    put t!( ) and tf!( ) around the texts in src/, so they are shown in the language of the window
  tools/lang.py add     put texts without a translation into lang/*.po, empty
  tools/lang.py check   say what is not wrapped, not translated, or translated and not used any more

It reads the source as text and goes by where a string stands: see HIDDEN, INSIDE and the lists after them.
`wrap` can be run again at any time and on any checkout, it changes nothing that is done already."""
import bisect
import collections
import glob
import os
import re
import sys

os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))

# Files whose texts nobody sees in the window: the command line, lists for ffmpeg, shaders, tests.
NOT_SHOWN = re.compile(
    r"tests?\.rs$|/tests/|walk\.rs$|ui/agree\.rs$|_tests\.rs$|src/(cli|presence)\.rs|model/(fuzz|hostile)\.rs|media/(formats|hdr|spec|thumbs|tools)\.rs"
    r"|render/(footage|chain|blur|text)\.rs|render/chain/|export/(globe|awake)\.rs|ui/(keys|mac|widgets/icons)\.rs|ui/settings/presets\.rs"
)

# Calls whose strings are for the program and not for people.
HIDDEN = set("""expect env var_os var contains starts_with ends_with split split_once strip_prefix strip_suffix trim_end_matches
    unique id_salt make_persistent_id from_id_salt load_texture join arg args push_id cfg serde ns_string transmute get insert
    include_str include_bytes copy_text class_addMethod unreachable eprintln println print panic assert assert_eq assert_ne
    with_extension dropdown our_dir extension is_none_or contains_key eq_ignore_ascii_case link from_hash_of key with_title run_native
    pretty parse value slot unwrap_or_default modal concat t tf text_in writeln write eq all env_remove words change own now rename_all
    split_terminator debug_assert Some_key user_of bind by_name add_bus preset with keyed open_first Tab""".split())

# Our own widgets translate what they are given, so plain English is right there.
INSIDE = set("""say complain group fold sample row icon_button icon_at play_at toggle choice tabs big main export window empty plus
    opener chip switch sign job mark plain show pair toggle_room both fits given text_in""".split())

# In these even a short word in small letters is for people.
SHOWN = set("""label text weak strong small heading button small_button checkbox radio radio_value selectable_label selectable_value menu_button
    on_hover_text on_disabled_hover_text on_hover_text_at_pointer hint_text suffix prefix custom_formatter""".split())

# Folders where every text is shown by whoever holds it. Elsewhere only messages are wrapped, names are translated where they are drawn.
WINDOW = re.compile(r"src/ui/")
MESSAGE = set("Err ok_or ok_or_else map_err format argument".split())

# What is no text although it looks like one.
NO_TEXT = re.compile(
    r"""^-[a-z]|^[a-z]+(_[a-z]+)+$|\\|=|^WEBVTT|^Arial$|:0$|^(core|iso) media|^(\{[^}]*\}|[\W\d_])*$|^(Ctrl|Alt|Shift|Super)\+|^(look|lut|saved|effect|open-)\s?\{|\.(rustcut|png|cube|lock|json|mp4|wav)$|^(https?|socks5):|^DOMAIN_|^\w+\([^)]*[,*)][^)]*\)$|^value \+ |^"\w+"$|^(Wipe|Push)[A-Z]|^\[Script|^ mp4 m4v|^TITLE "|^/select|^[A-Z0-9_]+$(?<!OK)(?<!TITLE)|^#|^\{[a-z]*\}_|^\\u|:\?\}"""
)

TOKEN = re.compile(r'//[^\n]*|/\*.*?\*/|b?r(#*)".*?"\1|b?"(?:\\.|[^"\\])*"|\'(?:\\[^\n]*?|[^\'\\\n])\'', re.S)
TEST = re.compile(r"(?ms)^( *)#\[(?:cfg\(test\)|test)\]\n(?:\1#\[[^\n]*\n)*\1[^\n;]*\{\n.*?^\1\}\n|^( *)#\[cfg\(test\)\]\n[^\n]*;\n")
# Names in a table and in a function that hands out &'static str are keys, whoever draws them translates them.
TABLE = re.compile(r"\b(?:const|static)\s+(?:mut\s+)?\w+\s*:")
KEYS = re.compile(r"\bfn \w+[^{;]*->[^{;]*&'static (?:str|\[&'static str\])[^{;]*\{")

# These get into projects, where they are the same in every language. Tracks and groups with such a name are shown translated.
# The same is said of anything by a comment "// stays English" above it.
SAVED = ["Sound {i}", "Sound {id}", "Voice", "Part {n}", "Track {}", "Chapter {}", "Video {n}", "Audio {n}", "Video ", "Audio ", "Room",
         "My page {n}", "rustcut project", "Test signal"]

Text = collections.namedtuple("Text", "file line at end literal key call table wrapped")


# Words for the search of English speakers and names of keys: these have no translation of their own.
ENGLISH = set("""No space left|os error 112|not enough space|Permission denied|Read-only file system|Access is denied|File too large
Error while opening encoder|Could not open encoder|OpenEncodeSession|Invalid data|Cannot load|No capable devices|Unknown encoder|Windows-1251|Windows-1252
export more|missing files|project motion blur|shape parts|camera target|animation numbers|effect of a clip|mixer settings|fit music|lined up
Semicolon|Comma|Period|Backtick|Home|Escape|Movies|Videos|Twemoji COLRv0|Slowed + reverb|Nightcore""".replace("\n", "|").split("|"))


def blank(s):
    return re.sub(r"[^\n]", " ", s)


def plain(literal):
    """the text of a literal as the program has it"""
    s = literal[1:-1]
    s = re.sub(r"\\\n\s*", "", s)
    s = re.sub(r"\\u\{([0-9a-fA-F]+)\}", lambda m: chr(int(m[1], 16)), s)
    return re.sub(r"\\(.)", lambda m: {"n": "\n", "t": "\t", "0": "\0"}.get(m[1], m[1]), s)


ENGLISH_ITEM = re.compile(r"// stays English[^\n]*\n")


def english(source, code):
    """the places of what says that it stays English, up to the end of the item"""
    out = []
    for m in ENGLISH_ITEM.finditer(source):
        depth = 0
        for end in range(m.end(), len(code)):
            depth += {"(": 1, "[": 1, "{": 1, ")": -1, "]": -1, "}": -1}.get(code[end], 0)
            # `if a { "b" } else { "c" };` goes on after the first brace
            over = code[end] in ";," or code[end] == "}" and not re.match(r"\s*(else\b|[;,.?)])", code[end + 1:end + 60])
            if depth < 0 or depth == 0 and over:
                break
        out.append(range(m.start(), end + 1))
    return out


# all words here are parts of sentences, short ones too
SENTENCES = "src/model/words.rs"


def human(key, call):
    words = re.sub(r"\{[^{}]*\}", "", key)
    if NO_TEXT.search(key) or not re.search(r"[A-Za-z]", words):
        return False
    return call in SHOWN or call in ("format", "Set") or call == "search" or " " in words.strip() or bool(re.match(r"[^a-z]*[A-Z]", words))


def texts(path):
    """every string of a file that people may see, and where it stands"""
    source = open(path, encoding="utf8").read()
    source_ = TEST.sub(lambda m: blank(m[0]), source)
    tokens = [m for m in TOKEN.finditer(source_)]
    code = list(source_)
    for m in tokens:
        code[m.start() : m.end()] = blank(m[0])
    code = "".join(code)
    lines = [m.start() for m in re.finditer("\n", source)]
    # for every place the bracket it is in, and the call before that bracket
    opened, around = [], []
    calls = {}
    wanted = [m for m in tokens if m[0][0] == '"']
    places = {m.start() for m in wanted}
    tables, depth_of_table = [], None
    starts = {m.end() for m in TABLE.finditer(code)}
    bodies = {m.end() - 1 for m in KEYS.finditer(code)}
    in_body = []
    for i, c in enumerate(code):
        if i in starts and depth_of_table is None:
            depth_of_table = len(opened)
        if c in "([{":
            opened.append(i)
            if i in bodies:
                in_body.append(len(opened))
        elif c in ")]}" and opened:
            if in_body and in_body[-1] == len(opened):
                in_body.pop()
            opened.pop()
        elif c == ";" and depth_of_table == len(opened):
            depth_of_table = None
        if depth_of_table is not None and len(opened) < depth_of_table:
            depth_of_table = None
        if i in places:
            calls[i] = (list(opened), depth_of_table is not None or bool(in_body))

    def name(at):
        m = re.search(r"(\w+)(!?)(?:::<[^()]*>)?\s*$", code[max(0, at - 60) : at])
        return m[1] if m and code[at] in "([" else None

    out = []
    skip = english(source, code)
    for m in wanted:
        if any(m.start() in r for r in skip):
            continue
        around, table = calls[m.start()]
        call, wrapped, inside = None, None, False
        for at in reversed(around):
            n = name(at)
            if code[at] == "{":
                break  # what stands in a closure or a branch is on its own
            if n in ("vec", "into", "from", "new", "to_string", "Some", "and_then", "then_some", "map_or", "unwrap_or", None) or code[at] == "[":
                # these only hand it on
                inside |= n == "new" and bool(re.search(r"\b(Row|Entry)::new\s*$", code[max(0, at - 20) : at]))
                call = call or n
                continue
            call = n
            break
        # the first thing a dropdown is given is its id
        if call == "dropdown" and code[: m.start()].rstrip()[-1] != "(":
            call = "label"
        first = name(around[-1]) if around and code[around[-1]] == "(" else None
        if first == "text_in" and code[: m.start()].rstrip()[-1] == "(":
            continue  # says where the word is seen
        if first in ("t", "tf", "text_in"):
            wrapped = first
        if call == "format":
            call = "argument"
        if re.search(r"\bformat!\(\s*$", code[max(0, m.start() - 60) : m.start()]):
            call = "format"
        after = code[m.end() : m.end() + 6].lstrip()
        before = code[max(0, m.start() - 4) : m.start()].rstrip()
        # units are compared, `row::number` translates them
        table |= bool(re.search(r"\bunit:\s*$", code[max(0, m.start() - 9) : m.start()]))
        # tabs are opened by their names
        table |= "open_tab" in source[source.rfind("\n", 0, m.start()) : m.start()]
        pattern = after.startswith("=>") or re.match(r"\|[^|]|[)\s]*=[^=>]", after) or after[:2] in ("==", "!=") or before[-2:] in ("==", "!=")
        abi = re.search(r"\bextern\s*$", code[max(0, m.start() - 10) : m.start()])
        attribute = abi or re.search(r"#\[[^\]]*$", code[max(0, m.start() - 80) : m.start()])
        if re.search(r"\bsearch:\s*$", code[max(0, m.start() - 12) : m.start()]):
            call, table = "search", True
        key = plain(m[0])
        # a pattern of format! that is only a number with its unit has to be shown with the right point too
        if path == SENTENCES and re.fullmatch("[a-z]+", key):
            table = True
        elif pattern or attribute or not (wrapped or human(key, call)):
            continue
        line = bisect.bisect_left(lines, m.start()) + 1
        out.append(Text(path, line, m.start(), m.end(), m[0], key, "inside" if inside else call, table, wrapped))
    return source, code, out


def files():
    return [p for p in sorted(glob.glob("src/**/*.rs", recursive=True)) if not NOT_SHOWN.search(p)]


def loose(t):
    """a text that would stay English because nothing translates it"""
    if t.wrapped or t.table or t.key in SAVED or t.key in ENGLISH or t.call in HIDDEN or t.call in INSIDE or t.call == "inside":
        return False
    if WINDOW.search(t.file):
        return True
    # what goes to ffmpeg must not get a comma for a point
    words = re.sub(r"\{[^{}]*\}", "", t.key)
    return t.call in MESSAGE and "=" not in t.key and bool(re.search(r"[A-Za-z]{2,}[,.:]? |^[A-Z][a-z]+ | [a-z]{2,}", words))


def wrap():
    changed = 0
    for path in files():
        source, code, found = texts(path)
        for t in reversed([t for t in found if loose(t)]):
            changed += 1
            if t.call == "format":
                at = code.rindex("format!", 0, t.at)
                source = source[:at] + "tf!" + source[at + len("format!") :]
            else:
                source = source[: t.at] + "t!(" + t.literal + ")" + source[t.end :]
        if any(loose(t) for t in found):
            open(path, "w", encoding="utf8").write(source)
    print(f"{changed} texts wrapped, now: cargo fmt")


def quote(text):
    for a, b in (("\\", "\\\\"), ('"', '\\"'), ("\n", "\\n"), ("\t", "\\t")):
        text = text.replace(a, b)
    return f'"{text}"'


def read(path):
    """(context, text) -> (translation, notes for translators), and what stands above the first text"""
    out, notes, parts, at = {}, [], ["", "", ""], None
    head, pending = [], []

    def done():
        if parts[1]:
            out[(parts[0], parts[1])] = (parts[2], notes[:])

    for line in open(path, encoding="utf8").read().split("\n") + ['msgid ""']:
        m = re.match(r'(msgctxt|msgid|msgstr)?\s*(".*")\s*$', line)
        if line.startswith("#") and not line.startswith("# ---"):
            (pending if out or parts[1] or line.startswith("#.") else head).append(line)
        if not m:
            continue
        if m[1] in ("msgctxt", "msgid") and at in (None, 2):
            done()
            parts, notes, pending = ["", "", ""], [l for l in pending if l.startswith("#.")], []
        at = {"msgctxt": 0, "msgid": 1, "msgstr": 2}.get(m[1], at)
        parts[at] += plain(m[2])
    return out, head


def same():
    return set(open("lang/same.txt", encoding="utf8").read().split())


def needs(key, same):
    """has it a word that is not the same in every language"""
    return any(w not in same for w in re.findall(r"[^\W\d_][\w.+-]*\w|[^\W\d_]", re.sub(r"\{[^{}]*\}", " ", key)))


# What a macro puts together, or a unit in a table: this script can not see that it is a text.
PUT_TOGETHER = ["“{name}”"] + [f"{band} {what}" for band in ("Low cut", "Low", "Mid 1", "Mid 2", "High", "High cut") for what in ("frequency", "gain", "sharpness")]
PUT_TOGETHER += [" oct", " st", "in "]

# texts that are only seen where the context is given, so one without it is not needed
ELSEWHERE = set()


def wanted():
    """every text that needs a translation, with the files it is in"""
    out, keep, plain = collections.OrderedDict(), same(), set()
    for path in files():
        for t in texts(path)[2]:
            if t.call in HIDDEN and not t.wrapped or t.key in SAVED and not t.table or t.key in ENGLISH or not needs(t.key, keep):
                continue
            # names in lower folders come from tables of all kinds, what is put together there is only shown inside of tf!( )
            if t.call == "format" and not loose(t):
                continue
            out.setdefault(t.key, [])
            if t.wrapped != "text_in":
                plain.add(t.key)
            if path[4:] not in out[t.key]:
                out[t.key].append(path[4:])
    ELSEWHERE.update(set(out) - plain)
    out.update({key: ["model/sound_effect.rs"] for key in PUT_TOGETHER})
    for line in open("assets/emoji.txt", encoding="utf8"):
        if line.startswith("# "):
            out[line[2:].strip()] = ["model/emoji.rs"]
    return out


def add():
    want = wanted()
    for path in glob.glob("lang/*.po"):
        have, head = read(path)
        code = os.path.basename(path)[:-3]
        lines, section = head + ['msgid ""', 'msgstr ""', f'"Language: {code}\\n"', '"Content-Type: text/plain; charset=UTF-8\\n"'], None
        for key, where in want.items():
            if where[0] != section:
                section = where[0]
                lines += ["", f"# ---------- {section} ----------"]
            contexts = [k for k in have if k[1] == key and k[0]]
            if contexts and key in ELSEWHERE:
                have.pop(("", key), None)
            else:
                contexts.append(("", key))
            for context, text in contexts:
                text, notes = have.pop((context, key), ("", []))
                lines += ["", *notes] + [f"msgctxt {quote(context)}"] * bool(context) + [f"msgid {quote(key)}", f"msgstr {quote(text)}"]
        open(path, "w", encoding="utf8").write("\n".join(lines).strip() + "\n")
        for (context, key), (text, _) in have.items():
            print(f"{path}: nobody uses {quote(key)} any more, it was {quote(text)}")


def values(pattern):
    """the names in a pattern of format!, those without one have their number"""
    pattern = pattern.split("{=")[0]
    found = re.findall(r"\{([^{}:|]*)[^{}]*\}", pattern.replace("{{", "").replace("}}", ""))
    return {(n.strip() or str(sum(not f.strip() for f in found[: i + 1]))) for i, n in enumerate(found)}


# What looks for something by its name, or compares: a translated text is not found there.
LOOKED_UP = re.compile(r"\b(?:find|by_name|preset|position|contains|starts_with|strip_prefix|split_once|at|go_to|open|bind)\(&?(?:t|tf)!\(|[=!]= ?&?t!\(")


def check():
    """what is wrong, one line each"""
    bad = []
    for path in files():
        for i, line in enumerate(open(path, encoding="utf8"), 1):
            if LOOKED_UP.search(line) and not line.lstrip().startswith("//"):
                bad.append(f"{path}:{i}: a translated text is looked for or compared, write it without t!( ) and with // stays English above")
    for path in files():
        bad += [f"{t.file}:{t.line}: {t.literal} is not in t!( ), run tools/lang.py wrap" for t in texts(path)[2] if loose(t)]
    want = wanted()
    for t, where in want.items():
        if re.search(r"\}\{", t.replace("{{", "").replace("}}", "")) and any("tf" == x.wrapped for p in where for x in texts("src/" + p)[2] if x.key == t):
            bad.append(f"src/{where[0]}: {quote(t)} has two values without a word between them, nobody can tell them apart")
    for path in sorted(glob.glob("lang/*.po")):
        have = read(path)[0]
        # what sentences ask words for, some word has to know
        known = {q.strip() for t, _ in have.values() if "{=" in t for q in re.findall(r"[|=]([^|:}]+):", t[t.index("{=") :])}
        for (_, key), (text, _) in have.items():
            for q in re.findall(r"\{[^{}:|=]*:([^{}|]+)\}", text.split("{=")[0]):
                if f":{q}}}" not in key and q.strip() not in known:
                    bad.append(f"{path}: no word says how it is after {quote(q)}, which {quote(text)} asks for")
        for key, where in want.items():
            there = any(text and k == key for (_, k), (text, _) in have.items()) if key in ELSEWHERE else have.get(("", key), ("",))[0]
            if not there:
                bad.append(f"{path}: no translation of {quote(key)}, which is in src/{where[0]}")
        for (_, key), (text, _) in have.items():
            if key not in want:
                bad.append(f"{path}: nobody uses {quote(key)}")
            # {=} at the end: it says less than the English on purpose, or nothing at all
            elif text and not text.endswith("{=}") and values(text) != values(key):
                bad.append(f"{path}: {quote(text)} has other values than {quote(key)}")
            elif text and [len(key) - len(key.lstrip()), len(key) - len(key.rstrip())] != [len(text) - len(text.lstrip()), len(text) - len(text.rstrip())]:
                bad.append(f"{path}: {quote(text)} needs the same spaces at its ends as {quote(key)}")
    return bad


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else "check"
    if what == "wrap":
        wrap()
    elif what == "add":
        add()
    elif what == "check":
        bad = check()
        print("\n".join(bad))
        # a text without a translation is shown in English, that stops nobody
        if any(": no translation of" not in b for b in bad):
            sys.exit(f"{len(bad)} texts to look at, docs/RECIPES.md says how: A text on the screen")
    elif what == "list":
        for path in files():
            for t in texts(path)[2]:
                print(f"{path[4:]}:{t.line}", t.call, quote(t.key))
