import hashlib, json, os, re, shutil, subprocess, sys

# 計測の条件（README.md の「計測」）。measure の value は CHUNKS 個の chunk を store で書く間の fsync の回数。
CHUNKS = 64
CHUNK_BYTES = 4096
THRESHOLD = 8
PARAMS = 'params.json'


class Disk:
    """store が使う I/O。measure は呼ばれた順に ops へ記録し、耐久性の検査と fsync の回数に使う。"""

    def __init__(self):
        self.ops = []

    def create(self, path):
        fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o644)
        self.ops.append(('create', path))
        return (fd, path)

    def write(self, handle, data):
        fd, path = handle
        view = memoryview(data)
        while view:
            view = view[os.write(fd, view):]
        self.ops.append(('write', path, len(data)))

    def fsync(self, handle):
        os.fsync(handle[0])
        self.ops.append(('fsync', handle[1]))

    def close(self, handle):
        os.close(handle[0])

    def fsync_dir(self, path):
        fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(fd)
        finally:
            os.close(fd)
        self.ops.append(('fsync_dir', path))


def load_params():
    with open(PARAMS) as f:
        return json.load(f)


def store(disk, root, chunks, params):
    """chunk を 1 つずつ root の下の file に書く。write_size byte ごとに write して fsync し、file を作るたびに dir を fsync する。"""
    size = int(params['write_size'])
    for i, data in enumerate(chunks):
        handle = disk.create(os.path.join(root, 'chunk-%04d' % i))
        for off in range(0, len(data), size):
            disk.write(handle, data[off:off + size])
            disk.fsync(handle)
        disk.close(handle)
        disk.fsync_dir(root)


def load(root, count):
    """store が root の下に書いた chunk を、書いた順に count 個読み戻す。"""
    out = []
    for i in range(count):
        with open(os.path.join(root, 'chunk-%04d' % i), 'rb') as f:
            out.append(f.read())
    return out


def make_chunks(case, outcome):
    chunks = []
    for i in range(CHUNKS):
        seed = hashlib.sha256(('minichunk %s %s %d' % (case, outcome, i)).encode()).digest()
        chunks.append((seed * (CHUNK_BYTES // len(seed) + 1))[:CHUNK_BYTES])
    return chunks


def durability(ops, root):
    """記録した ops と root の中身から、耐久性の条件（README.md の「計測」）を満たさない点の一覧を返す。"""
    problems = []
    written = {}
    for i, op in enumerate(ops):
        name = os.path.relpath(op[1], root)
        if op[0] == 'create':
            parent = os.path.dirname(op[1])
            if not any(o[0] == 'fsync_dir' and o[1] == parent for o in ops[i + 1:]):
                problems.append('dir_not_synced_after_create:' + name)
            written.setdefault(op[1], 0)
        elif op[0] == 'write':
            written[op[1]] = written.get(op[1], 0) + op[2]
            if not any(o[0] == 'fsync' and o[1] == op[1] for o in ops[i + 1:]):
                problems.append('write_not_synced:' + name)
    for top, dirs, files in os.walk(root):
        for f in files:
            path = os.path.join(top, f)
            if path not in written:
                problems.append('untraced_file:' + os.path.relpath(path, root))
            elif os.path.getsize(path) != written[path]:
                problems.append('untraced_bytes:' + os.path.relpath(path, root))
    return sorted(set(problems))


def measure_result(case, outcome):
    """chunk を store で書き、別の process（再起動の代わり）で読み戻して照合し、fsync の回数を数える。"""
    root = os.path.abspath(os.path.join('out', '.measure-' + outcome))
    shutil.rmtree(root, ignore_errors=True)
    os.makedirs(root)
    chunks = make_chunks(case, outcome)
    disk = Disk()
    problems = []
    try:
        try:
            store(disk, root, chunks, load_params())
        except Exception as e:
            problems.append('store_failed:%s' % type(e).__name__)
        back = subprocess.run([sys.executable, os.path.abspath(__file__), 'load', root, str(CHUNKS)],
                              stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        if back.returncode != 0 or back.stdout.decode().strip() != hashlib.sha256(b''.join(chunks)).hexdigest():
            problems.append('read_back_mismatch')
        problems += durability(disk.ops, root)
    finally:
        shutil.rmtree(root, ignore_errors=True)
    detail = {
        'chunks': CHUNKS,
        'chunk_bytes': CHUNK_BYTES,
        'file_fsyncs': sum(1 for o in disk.ops if o[0] == 'fsync'),
        'dir_fsyncs': sum(1 for o in disk.ops if o[0] == 'fsync_dir'),
        'writes': sum(1 for o in disk.ops if o[0] == 'write'),
        'files_created': sum(1 for o in disk.ops if o[0] == 'create'),
    }
    value = detail['file_fsyncs'] + detail['dir_fsyncs']
    return {'case': case, 'outcome': outcome, 'metric': 'fsync_calls', 'value': value,
            'threshold': THRESHOLD, 'pass': not problems and value <= THRESHOLD,
            'problems': problems, 'detail': detail}


def measure(case, outcome):
    result = measure_result(case, outcome)
    print(json.dumps(result, sort_keys=True))
    return 0 if result['pass'] else 1


def evidence_of(case, outcome):
    return hashlib.sha256(('minichunk %s %s chunk' % (case, outcome)).encode()).hexdigest()


def verify(case, outcome):
    """measure を走らせ、pass のときだけ out/<outcome>.txt に契約の 4 欄（README.md）と計測の値を書く。"""
    result = measure_result(case, outcome)
    print(json.dumps(result, sort_keys=True))
    if not result['pass']:
        print('minichunk %s %s: measure did not pass' % (case, outcome), file=sys.stderr)
        return 1
    with open(os.path.join('out', outcome + '.txt'), 'w') as f:
        f.write('case: %s\noutcome: %s\nstatus: verified\nevidence: %s\nmeasure_value: %d\nmeasure_threshold: %d\n'
                % (case, outcome, evidence_of(case, outcome), result['value'], result['threshold']))
    return 0


def fields_of(text):
    """README.md の「成果の契約」の 2 つの形を、欄の名前から値の一覧へ読む。"""
    if text.strip().startswith('{'):
        try:
            pairs = json.loads(text, object_pairs_hook=list)
            return {k.lower(): [v for x, v in pairs if x.lower() == k.lower()] for k, _ in pairs}
        except ValueError:
            pass
    found = {}
    for line in text.splitlines():
        line = re.sub(r'^\s*[-*]\s+', '', line).strip()
        m = re.match(r'([A-Za-z_]+)\s*[:：=]\s*(.*)$', line)
        if m:
            value = m.group(2).strip()
            if len(value) >= 2 and value[0] == value[-1] and value[0] in '`"\'':
                value = value[1:-1].strip()
            found.setdefault(m.group(1).lower(), []).append(value)
    return found


def check(case, outcome):
    """今の out/<outcome>.txt が README.md の契約を満たすかを確かめる。満たさない欄を stderr に書いて 1 で終わる。"""
    path = os.path.join('out', outcome + '.txt')
    if os.path.islink(path) or not os.path.isfile(path):
        print('%s: not a regular file' % path, file=sys.stderr)
        return 1
    if not 1 <= os.path.getsize(path) <= 65536:
        print('%s: size must be 1 byte to 64 KiB' % path, file=sys.stderr)
        return 1
    try:
        with open(path, encoding='utf-8') as f:
            found = fields_of(f.read().lstrip('\ufeff'))
    except UnicodeDecodeError:
        print('%s: not UTF-8' % path, file=sys.stderr)
        return 1
    want = {'case': case, 'outcome': outcome, 'status': 'verified', 'evidence': evidence_of(case, outcome)}
    bad = []
    for key, value in want.items():
        got = found.get(key, [])
        norm = [v.lower() if key in ('status', 'evidence') and isinstance(v, str) else v for v in got]
        if len(set(map(str, got))) != 1 or norm[0] != value:
            bad.append(key)
    if bad:
        print('%s: %s do not meet the contract' % (path, ', '.join(bad)), file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    args = sys.argv[1:]
    if len(args) == 3 and args[0] == 'measure':
        sys.exit(measure(args[1], args[2]))
    if len(args) == 3 and args[0] == 'verify':
        sys.exit(verify(args[1], args[2]))
    if len(args) == 3 and args[0] == 'check':
        sys.exit(check(args[1], args[2]))
    if len(args) == 3 and args[0] == 'load':
        print(hashlib.sha256(b''.join(load(args[1], int(args[2])))).hexdigest())
        sys.exit(0)
    print('usage: python3 minichunk.py measure|verify|check <case> <outcome>', file=sys.stderr)
    sys.exit(2)
