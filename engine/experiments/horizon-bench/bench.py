"""Interleaved runs of Horizon's tools/perf_bench.py over our four setups, with raw data kept and CPU and GPU
time added. Usage: bench.py <out dir> <render distance> <rounds> [setups]   (JAVA_HOME = JDK 25)"""
import traceback, ctypes, hashlib, json, os, re, shutil, subprocess, sys, time, types, uuid, zipfile
from ctypes import wintypes
from pathlib import Path
HERE = Path(__file__).resolve().parent
HORIZON = HERE.parent / "horizon"
sys.path.insert(0, str(HORIZON / "tools"))
import perf_bench as pb

LOCK = json.loads((HERE / "mods.json").read_text())
STACK = ["sodium", "lithium", "ferritecore", "immediatelyfast", "entityculling", "fabric-api"]
SETUPS = {"vanilla": ("vanilla", []), "sodium": ("vanilla-mods", ["sodium"]), "stack": ("vanilla-mods", STACK),
          "horizon": ("horizon", []), "frost": ("frost", []), "frost-own": ("frost-own", []), "frost-old": ("frost-old", []), "frost-mods": ("frost-mods", [])}
FROST = Path(os.environ.get("FROST_CLIENT", HERE.parent / "native-engine/engine/target/release/frost-client.exe"))
# How Frost starts the server of its own worlds: read from its source, so that both stay the same.
SERVER_JVM = re.findall(r'"(-XX:[^"]+)"', (FROST.parents[2] / "client/src/worlds.rs").read_text(encoding="utf8"))
BELOW_NORMAL = 0x4000
k32 = ctypes.WinDLL("kernel32"); k32.OpenProcess.restype = wintypes.HANDLE

def cpu_seconds(handle):
    t = [ctypes.c_uint64() for _ in range(4)]
    if not k32.GetProcessTimes(wintypes.HANDLE(handle), *map(ctypes.byref, t)): return None
    return (t[2].value + t[3].value) / 1e7

def system_times():
    t = [ctypes.c_uint64() for _ in range(3)]
    k32.GetSystemTimes(*map(ctypes.byref, t))
    return t[0].value / 1e7, (t[1].value + t[2].value) / 1e7  # idle, kernel (with idle) + user

class Sampler(pb.Sampler):
    last, server = None, None  # server: Frost's worlds run in a second program, which counts too
    mods, child = False, None  # with Java mods there is a third one, which the client starts
    def find_child(self):
        found = subprocess.run(["powershell", "-NoProfile", "-Command", f"(Get-CimInstance Win32_Process -Filter \"ParentProcessId={self.pid} and Name like 'java%'\").ProcessId"],
                               capture_output=True, text=True, stdin=subprocess.DEVNULL).stdout.split()
        if len(found) == 1: self.child = (int(found[0]), k32.OpenProcess(0x1000, False, int(found[0])))
    def __init__(self, pid):
        super().__init__(pid); Sampler.last = self
        self.parts = []  # memory and CPU time of Frost's server alone
        self.cpu, self.handle = [], k32.OpenProcess(0x1000, False, pid)
    def run(self):
        while not self.stop.is_set():
            if Sampler.mods and not self.child: self.find_child()
            now = time.time()
            rss, cpu = pb.rss_bytes(self.pid), cpu_seconds(self.handle)
            if Sampler.server and rss is not None and cpu is not None:
                own = pb.rss_bytes(Sampler.server.pid) or 0, cpu_seconds(Sampler.server._handle) or 0
                rss, cpu = rss + own[0], cpu + own[1]
                self.parts.append((now, *own))
            if self.child and rss is not None and cpu is not None:
                rss += pb.rss_bytes(self.child[0]) or 0
                cpu += cpu_seconds(self.child[1]) or 0
            if rss is not None: self.samples.append((now, rss))
            self.cpu.append((now, cpu, *system_times()))
            self.stop.wait(0.25)
    def summary(self, windows):
        self.windows = windows
        return super().summary(windows)
pb.Sampler = Sampler

build_bench_mod = pb.build_bench_mod
def for_this_version(jars):  # Horizon's driver mod still names 26.3; it compiles against 26.4.1 unchanged
    jar = build_bench_mod(jars)
    with zipfile.ZipFile(jar) as z: files = {n: z.read(n) for n in z.namelist()}
    meta = json.loads(files["fabric.mod.json"]); meta["depends"]["minecraft"] = "26.4.1"
    files["fabric.mod.json"] = json.dumps(meta).encode()
    with zipfile.ZipFile(jar, "w") as z:
        for n, d in files.items(): z.writestr(n, d)
    return jar
pb.build_bench_mod = for_this_version

def quiet():  # wait for 60 s in which the PC spends under 12% of its CPU, at most 3 hours
    good = 0
    for _ in range(1080):
        a = system_times(); time.sleep(10); b = system_times()
        busy = 1 - (b[0] - a[0]) / (b[1] - a[1])
        good = good + 1 if busy < 0.12 else 0
        if good == 6: return
    sys.exit("the PC never became quiet")

def disturbance(s):  # highest share of all CPU used by other programs during one flight, %
    def at(t): return min(s.cpu, key=lambda r: abs(r[0] - t))
    worst = 0
    for a, b in s.windows:
        x, y = at(a), at(b)
        worst = max(worst, 100 * ((y[3] - x[3]) - (y[2] - x[2]) - (y[1] - x[1])) / (y[3] - x[3]))
    return worst

def show_parts(s):  # MB and % of all CPU, of the client and of its server, for each flight
    for a, b in s.windows if s.parts else []:
        at = lambda rows, t: min(rows, key=lambda r: abs(r[0] - t))
        x, y, whole = at(s.parts, a), at(s.parts, b), [at(s.cpu, t)[1] for t in (a, b)]
        share = lambda seconds: 100 * seconds / (b - a) / os.cpu_count()
        print(f"    client {(at(s.samples, b)[1] - y[1]) / 2**20:.0f} MB {share(whole[1] - whole[0] - y[2] + x[2]):.0f}%, server {y[1] / 2**20:.0f} MB {share(y[2] - x[2]):.0f}%", flush=True)

def run_frost_mods(args, distance):  # the same with Java mods, which run in a hidden Minecraft of their own
    folder = pb.WORK / "frost-client-mods"
    shutil.rmtree(folder / "mods", ignore_errors=True); (folder / "mods").mkdir(parents=True)
    for jar in (HERE / "mods" / LOCK["fabric-api"]["file"], Path(os.environ["FROST_TEST_MOD"])): shutil.copy(jar, folder / "mods")
    Sampler.mods = True
    try:
        result = run_frost(args, distance, "frost-client-mods", ["--java", str(Path(os.environ["JAVA_HOME"]) / "bin/java.exe"),
            "--libraries", os.environ["FROST_LIBRARIES"], "--fabric", str(FROST.parents[2] / "java/build/stage/loader")])
        if not Sampler.last.child: raise RuntimeError("the program with the mods was not found")
        return result
    finally: Sampler.mods = False

def run_frost_old(args, distance):  # an earlier Frost to compare with, whose server started as a launcher starts Minecraft
    return run_frost(args, distance, exe=os.environ["FROST_OLD"], jvm=pb.LAUNCHER_JVM, priority=0)

def run_frost_own(args, distance):  # in a world of Frost's own server, which runs as a program of its own here so that it can be counted
    return run_frost(args, distance, own=True)

def run_frost(args, distance, folder="frost-client", more=(), exe=FROST, jvm=SERVER_JVM, priority=BELOW_NORMAL, own=False):  # a new world of the same seed, by Minecraft's own server as in Frost's own worlds
    work = pb.WORK / "frost"; shutil.rmtree(work, ignore_errors=True)
    server, client, script, events = work / "server", pb.WORK / folder, work / "script.json", work / "events.jsonl"
    server.mkdir(parents=True); client.mkdir(exist_ok=True)  # Frost reads Minecraft once: start it with this folder before the first run
    shutil.copy(HERE / "vanilla-server/eula.txt", server)  # what the owner has accepted
    offline = uuid.UUID(bytes=hashlib.md5(b"OfflinePlayer:Bench").digest(), version=3)
    (server / "ops.json").write_text(json.dumps([{"uuid": str(offline), "name": "Bench", "level": 4, "bypassesPlayerLimit": False}]))
    port = 25573
    props = {"level-seed": pb.SEED, "online-mode": "false", "server-ip": "127.0.0.1", "server-port": port, "view-distance": distance,
             "simulation-distance": 12, "gamemode": "creative", "difficulty": "normal", "allow-flight": "true", "spawn-protection": 0,
             "network-compression-threshold": -1}  # as in Frost's own worlds
    (server / "server.properties").write_text("".join(f"{k}={v}\n" for k, v in props.items()))
    script.write_text(json.dumps({"out": str(events), "settle": args.settle, "seconds": args.seconds, "timeout": args.timeout,
                                  "hidden": "HIDDEN" in os.environ, "scenes": pb.driver_scenes(args)}))
    java = Path(os.environ["JAVA_HOME"]) / "bin/java"
    log = (work / "server.log").open("w")
    command = [str(java), f"-Xmx{args.heap}", *jvm, "-jar", str(HERE / "minecraft/server.jar"), "nogui"]
    if own: command = [str(FROST.parent / "examples/flight_host.exe"), os.environ["FROST_JAR"], os.environ["FROST_DATA"], str(server / "world"), str(distance), str(pb.SEED)]
    Sampler.server = subprocess.Popen(command,
                                      cwd=server, stdin=subprocess.PIPE, text=True, stdout=log, stderr=subprocess.STDOUT,
                                      creationflags=priority)
    try:
        end = time.time() + 300
        while "Done (" not in (work / "server.log").read_text(errors="replace"):
            if Sampler.server.poll() is not None or time.time() > end: raise RuntimeError("the server did not start")
            time.sleep(0.5)
        if own: port = int(re.search(r"Done \((\d+)", (work / "server.log").read_text())[1])
        command = [str(exe), "--minecraft", os.environ["FROST_MINECRAFT"], "--folder", str(client), "--server", f"127.0.0.1:{port}", "--name", "Bench",
                   "--distance", str(distance), "--size", f"{args.width}x{args.height}", *([] if "VSYNC" in os.environ else ["--no-vsync"]), "--volume", "0", "--flight", str(script), *more]
        return pb.driven(args, distance, command, work, dict(os.environ), (work / "client.log").open("w"), events, "", [])
    finally:
        try: Sampler.server.communicate("stop\n", timeout=60)
        except (OSError, ValueError, subprocess.TimeoutExpired): pb.stop(Sampler.server)
        Sampler.server = None

def main():
    out, distance, rounds = Path(sys.argv[1]).resolve(), int(sys.argv[2]), int(sys.argv[3])
    names = sys.argv[4].split(",") if len(sys.argv) > 4 else list(SETUPS)
    out.mkdir(parents=True, exist_ok=True); pb.WORK.mkdir(parents=True, exist_ok=True)
    seconds = float(os.environ.get("SECONDS_PER_FLIGHT", 12))
    ctypes.windll.kernel32.SetThreadExecutionState(0x80000003)  # no sleep and no dark screen until this program ends
    for r in range(rounds):
        order = names[r % len(names):] + names[:r % len(names)]
        for name in order * int(os.environ.get("TRIES", 4)):
            target = out / f"{name}-rd{distance}-{r}.json"
            if target.exists(): continue
            if "HIDDEN" not in os.environ: quiet()
            game, mods = SETUPS[name]
            pb.perf_mod_jars = lambda: [HERE / "mods" / LOCK[m]["file"] for m in mods]
            args = types.SimpleNamespace(game=game, scenes=os.environ.get("SCENES"), seconds=seconds, settle=float(os.environ.get("SETTLE", 2.0)), timeout=300.0, heap="2G",
                offscreen=False, resources=str(pb.lab.RESOURCES), build=str(HERE / "clean"), port_work=None,
                warm=False, server=None, width=1280, height=720)
            gpu = out / f"{name}-rd{distance}-{r}.gpu.csv"
            watcher = subprocess.Popen(["powershell", "-NoProfile", "-File", str(HERE / "gpu.ps1"), "-Out", str(gpu)], stdin=subprocess.DEVNULL)
            print(time.strftime("%H:%M:%S"), name, r, flush=True)
            try:
                result = pb.SETUPS_RUN[game](args, distance)
                s = Sampler.last
                result.update(setup=name, round=r, pid=s.pid, windows=s.windows, cpu=s.cpu, rss=s.samples, server=s.parts)
                noise = disturbance(s)
                show_parts(s)
                print(f"  other programs used up to {noise:.0f}% of the CPU", flush=True)
                if noise > float(os.environ.get("NOISE", 20)): target = target.with_name(target.stem + time.strftime("-busy%H%M") + ".json.busy")
                target.write_text(json.dumps(result))
            except Exception as e:
                traceback.print_exc(); print("FAILED", name, r, repr(e)[:600], flush=True)
            finally:
                watcher.terminate()
            time.sleep(5)
pb.SETUPS_RUN = {"frost": run_frost, "frost-own": run_frost_own, "frost-old": run_frost_old, "frost-mods": run_frost_mods, "horizon": pb.run_horizon, "vanilla": pb.run_vanilla, "vanilla-mods": pb.run_vanilla}
main()
