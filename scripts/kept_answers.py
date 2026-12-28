"""CalculiX's answers, kept so that nothing is solved twice.

An answer is kept under a hash of the very bytes CalculiX was given and of the program itself: whatever would
change it changes that. Set KEPT to a folder to keep them in; FRESH=1 solves all the same, and says where what
was kept differs.

    kept_answers.py folder OUT [--with FILE_OR_TEXT ...] [--spot=X,Y,Z] -- command ...

keeps all that a command writes to OUT, under what it is given `--with`. `--spot`: where its mesh is made fine.
It writes how far around as the last number of OUT/spot, and what is kept will do while the spot is within half that.
"""
import datetime, gzip, hashlib, json, math, os, re, shutil, subprocess, sys, tempfile, time

# How far apart two answers to the same question may be, of the most in them.
SAME = 1e-5
_programs = {}


def program(ccx):
    """(its version, a hash of it)"""
    if ccx not in _programs:
        said = subprocess.run([ccx, "-v"], capture_output=True, text=True).stdout
        found = re.search(r"ersion\s+(\S+)", said)
        _programs[ccx] = (found[1] if found else "?", hashlib.sha256(open(ccx, "rb").read()).hexdigest())
    return _programs[ccx]


def hashed(*parts):
    h = hashlib.sha256()
    for p in parts:
        p = p if isinstance(p, bytes) else str(p).encode()
        h.update(b"%d:" % len(p) + p)
    return h.hexdigest()


def columns(path):
    """The numbers of a file by what stands beside them: under which heading, on what kind of line, in which column"""
    out, head = {}, 0
    with (gzip.open if path.endswith(".gz") else open)(path, "rt") as f:
        for line in f:
            w = line.split()
            # (Lines of a .dat are all numbers, those of a .sol have a letter first.)
            kind = w.pop(0) if w and len(w[0]) == 1 and w[0].isalpha() else ""
            try:
                w = [float(x) for x in w]
            except ValueError:
                head += 1
                continue
            for k, x in enumerate(w):
                out.setdefault((head, kind, len(w), k), []).append(x)
    return out


def apart(a, b):
    """The furthest any number of one file is from the same of the other, of the most in its own column (beside
    the others of its kind: what is nought but for rounding is no answer of its own)"""
    a, b = columns(a), columns(b)
    if {k: len(v) for k, v in a.items()} != {k: len(v) for k, v in b.items()}:
        return math.inf
    worst = 0.0
    for k, x in a.items():
        off = max(abs(p - q) for p, q in zip(x, b[k]))
        most = max(max(map(abs, x)), 1e-3 * max(max(map(abs, v)) for o, v in a.items() if o[:3] == k[:3] and o[3] > 0 or o == k))
        worst = max(worst, off / most if most else off)
        if not math.isfinite(off):
            return math.inf
    return worst


def put(folder, files, record):
    """All at once, or not at all: many jobs run beside each other."""
    os.makedirs(os.path.dirname(folder), exist_ok=True)
    new = tempfile.mkdtemp(prefix=".new-", dir=os.path.dirname(folder))
    for name, path in files.items():
        with open(path, "rb") as i, gzip.open(f"{new}/{name}.gz", "wb", compresslevel=4) as o:
            shutil.copyfileobj(i, o)
    with open(f"{new}/record.json", "w") as o:
        json.dump(record, o)
    old = None
    if os.path.isdir(folder):
        old = tempfile.mkdtemp(prefix=".old-", dir=os.path.dirname(folder))
        try:
            os.rename(folder, old + "/was")
        except OSError:
            pass
    try:
        os.rename(new, folder)
    except OSError:
        # (Another job kept the same answer meanwhile.)
        shutil.rmtree(new)
    if old:
        shutil.rmtree(old, ignore_errors=True)


def note(record, now):
    return f"CalculiX {record['version']}, {record['threads']} thread{'s' if record['threads'] != 1 else ''}, " + ("solved now" if now else f"kept from {record['date']}")


def solve(ccx, work, job, threads=1):
    """Has CalculiX solve `work`/`job`.inp, or takes what it said before: (what it printed, a note of where from)"""
    kept, fresh = os.environ.get("KEPT"), os.environ.get("FRESH") == "1"
    version, own = program(ccx)
    folder = kept and os.path.join(kept, "decks", hashed(open(f"{work}/{job}.inp", "rb").read(), own))
    old = folder and os.path.exists(folder + "/record.json")
    if old and not fresh:
        record = json.load(open(folder + "/record.json"))
        with gzip.open(f"{folder}/dat.gz", "rb") as i, open(f"{work}/{job}.dat", "wb") as o:
            shutil.copyfileobj(i, o)
        return "Job finished", note(record, False)
    # (Its solver on several threads has now and then given a wrong answer without a word.)
    if fresh:
        threads = 1
    env = dict(os.environ, OMP_NUM_THREADS=str(threads), CCX_NPROC_STIFFNESS=str(threads), CCX_NPROC_EQUATION_SOLVER=str(threads))
    began = time.time()
    p = subprocess.run([ccx, "-i", job], cwd=work, env=env, capture_output=True, text=True)
    record = dict(version=version, threads=threads, date=datetime.date.today().isoformat(), seconds=round(time.time() - began), checked=fresh)
    said = note(record, True)
    if kept and "Job finished" in p.stdout and "*ERROR" not in p.stdout and os.path.exists(f"{work}/{job}.dat"):
        if old:
            off = apart(f"{folder}/dat.gz", f"{work}/{job}.dat")
            said += f"; what was kept {'was the same' if off <= SAME else f'DIFFERED by {off:.1e} and is replaced'}"
        put(folder, {"dat": f"{work}/{job}.dat"}, record)
    return p.stdout, said


def main():
    split = sys.argv.index("--")
    args, command = sys.argv[1:split], sys.argv[split + 1:]
    assert args.pop(0) == "folder", __doc__
    out, given, spot, k = args.pop(0), [], None, None
    for a in args:
        if a.startswith("--spot="):
            spot = [float(x) for x in a[7:].split(",")]
        elif a in ("--with", "--spot"):
            k = a
        elif k == "--spot":
            spot = [float(x) for x in a.split(",")]
        else:
            given.append(open(a, "rb").read() if os.path.isfile(a) else a)
    kept, fresh = os.environ.get("KEPT"), os.environ.get("FRESH") == "1"
    home = kept and os.path.join(kept, "folders", hashed(*given))
    old = None
    for d in sorted(os.listdir(home)) if home and os.path.isdir(home) else []:
        if d.startswith(".") or not os.path.exists(f"{home}/{d}/record.json"):
            continue
        r = json.load(open(f"{home}/{d}/record.json"))
        if spot is None or r["spot"] and math.dist(spot, r["spot"][:3]) <= 0.5 * r["spot"][3]:
            old = f"{home}/{d}"
            break
    if old and not fresh:
        os.makedirs(out, exist_ok=True)
        for f in os.listdir(old):
            if f.endswith(".gz"):
                with gzip.open(f"{old}/{f}", "rb") as i, open(f"{out}/{f[:-3]}", "wb") as o:
                    shutil.copyfileobj(i, o)
        print(f"kept from {r['date']}, solved in {r['seconds']} s" + (", checked" if r["checked"] else ""))
        return 0
    began = time.time()
    done = subprocess.run(command).returncode
    files = {f: f"{out}/{f}" for f in os.listdir(out)} if os.path.isdir(out) else {}
    if done or not files or not kept:
        return done
    where = [float(x) for x in open(f"{out}/spot").read().split()] if "spot" in files else None
    if old:
        same = set(files) == {f[:-3] for f in os.listdir(old) if f.endswith(".gz")}
        off = max(apart(f"{old}/{f}.gz", p) for f, p in files.items()) if same else math.inf
        print(f"what was kept {'was the same' if off <= SAME else f'DIFFERED by {off:.1e} and is replaced'}")
    put(old or f"{home}/{hashed(*(where or []))[:16]}", files, dict(date=datetime.date.today().isoformat(), seconds=round(time.time() - began), spot=where, checked=fresh))
    return 0


if __name__ == "__main__":
    sys.exit(main())
