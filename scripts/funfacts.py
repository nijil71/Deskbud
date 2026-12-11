# Builds src/services/funfacts.json: the brief's "Did you know" facts, from English Wikipedia's
# "Did you know" hooks (dataset derenrich/enwiki-did-you-know on Hugging Face, CC BY 3.0).
#
#   1. download its yearly parquet files into a folder (dyk_2004.parquet … dyk_2024.parquet)
#   2. python -I scripts/funfacts.py <that folder> src/services/funfacts.json   (needs pyarrow)
#
# Which facts: 2010 on; short enough for a bubble; nothing grim, political or religious (it's the
# first thing you read in the morning); nothing that only made sense on its day ("today", "pictured").
# Ranked by Wikipedia's own "quirky" slot (the last hook of each set) and how many people read the
# article when it ran (2017 on). Output: [[fact without "that" or "?", article], ...], best first.
import sys, glob, re, json, bisect, collections
import pyarrow as pa, pyarrow.parquet as pq

KEEP = 3000
src, out = sys.argv[1], sys.argv[2]
rows = pa.concat_tables([pq.read_table(f) for f in sorted(glob.glob(src + "/*.parquet"))], promote_options="default").to_pylist()

# the quirky slot: the last hook of each set that ran together
sets = collections.defaultdict(list)
for r in rows: sets[r["timestamp"]].append(r)
quirky = {id(max(s, key=lambda r: r["order"])) for s in sets.values() if len(s) >= 5}

GRIM = re.compile(r"\b(kill|killed|killing|killer|murder\w*|death|deaths|died|dies|dead|dying|suicide|rape\w*|war|wars|wartime|nazi\w*|hitler|holocaust|genocide|massacre\w*|execut\w*|bomb\w*|terror\w*|shot|shoot\w*|guns?|gunman|abus\w*|tortur\w*|slave\w*|slavery|cancer|disease|corpse|bodies|funeral|grave|graves|assassin\w*|prison\w*|jail\w*|crash\w*|disaster|victims?|wounded|blood\w*|crime|criminal|sex\w*|porn\w*|drugs?|hijack\w*|attack\w*|racis\w*|lynch\w*|pandemic|covid\w*|coronavirus|isis|taliban|militant\w*|soldiers?|army|troops|battle\w*|weapon\w*|fatal\w*|injur\w*|arrest\w*|sentenced|convicted|trial|abortion|religio\w*|church|mosque|god|jesus|islam\w*|muslim|jewish|christian\w*|israel\w*|palestin\w*|trump|biden|obama|putin|election\w*|party|politician|senator|congress\w*|parliament\w*|minister|mp|sunk|sank|sinking|torpedo\w*|submarines?|navy|naval|military|warships?|rockets?|missiles?|babes?|hottest|sexiest|preyed|politic\w*|fuck\w*|shit\w*|penis\w*|vagina\w*|breasts?|nude|nudity|naked|testic\w*|anus|anal|butt|buttocks|bitch\w*|whores?|prostitut\w*|strip\w*|erotic\w*|condoms?|semen|sperm|feces|faeces|orgasm\w*|brothel\w*|nipples?|genital\w*|masturbat\w*|lesbian|gay|bisexual\w*|threesomes?|homosexual\w*|virgin\w*)\b|\w*fuck\w*", re.I)
DATED = re.compile(r"\b(today|tonight|this year|this week|yesterday|tomorrow|recently|currently|now|years ago|anniversary|upcoming|will be|is set to)\b|\((pictured|shown|illustrated|depicted|left|right|above|below|centre|center)\b", re.I)

def clean(t):
    t = re.sub(r"[​-‏⁠﻿]", "", t.strip())
    t = re.sub(r"^\.{2,}\s*", "", t)
    t = re.sub(r"^that,?\s+", "", t)
    return re.sub(r"\s+([,?.;:])", r"\1", re.sub(r"\s+", " ", t))

def ok(t):
    if not (45 <= len(t) <= 150) or "�" in t or not t.endswith("?"): return False
    if t.count('"') % 2 or t.count("(") != t.count(")"): return False
    if re.search(r"[\[\]{}<>|]|&\w+;|''", t): return False
    return not (GRIM.search(t) or DATED.search(t))

# page views, ranked within each year (0..1)
views = collections.defaultdict(list)
for r in rows:
    r["_v"] = max(r["day_before_views"] or 0, r["day_of_views"] or 0, r["day_after_views"] or 0)
    if r["_v"]: views[r["timestamp"].year].append(r["_v"])
for y in views: views[y].sort()

cand, seen = [], set()
for r in rows:
    if r["timestamp"].year < 2010 or not r["subject_article"]: continue
    t = clean(r["dyk_text"] or "")
    if not ok(t) or t.lower() in seen: continue
    seen.add(t.lower())
    y = r["timestamp"].year
    vr = bisect.bisect_left(views[y], r["_v"]) / len(views[y]) if r["_v"] else None
    q = id(r) in quirky
    if not (q or (vr is not None and vr >= 0.8)): continue
    cand.append(((1.0 if q else 0) + (vr if vr is not None else 0.3), t[:-1], r["subject_article"]))

cand.sort(key=lambda c: -c[0])
with open(out, "w", encoding="utf-8") as f:
    json.dump([[t, a] for _, t, a in cand[:KEEP]], f, ensure_ascii=False, separators=(",", ":"))
print(f"{len(cand)} candidates, kept {min(KEEP, len(cand))}")
