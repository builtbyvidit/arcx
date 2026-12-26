"""Builds every test program, then runs them two at a time so slow PCs are not overloaded.

Fails if a program does not build, runs no tests, or reports a failure."""
import os, re, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
build = subprocess.run(["cargo", "test", "--workspace", "--no-run", "--color", "never"], cwd=ROOT, capture_output=True, text=True)
if build.returncode:
    sys.exit(build.stderr)
programs = re.findall(r"Executable (?:unittests )?(\S+) \((.+?)\)", build.stderr)

def run(item):
    source, exe = item
    crate = re.search(r"build[\\/]([\w-]+)[\\/]", exe)[1].replace("arcx-", "")
    folder = os.path.join(ROOT, "crates", "app" if crate == "arcx" else crate)
    began = time.time()
    done = subprocess.run([os.path.join(ROOT, exe), "--test-threads=4"], cwd=folder, capture_output=True, text=True, errors="replace")
    counts = re.search(r"(\d+) passed; (\d+) failed; (\d+) ignored", done.stdout)
    passed, failed, ignored = map(int, counts.groups()) if counts else (0, 1, 0)
    print(f"{crate:7} {source:24} {passed:3} passed {failed} failed {ignored} ignored {time.time() - began:5.0f}s", flush=True)
    if failed or done.returncode:
        print(done.stdout[-3000:], done.stderr[-1500:])
    return passed, failed or int(done.returncode != 0 or passed == 0)

with ThreadPoolExecutor(2) as pool:
    results = list(pool.map(run, programs))
passed, failed = (sum(r[i] for r in results) for i in (0, 1))
print(f"{passed} passed, {failed} failed, {len(programs)} programs")
sys.exit(1 if failed or not programs else 0)
