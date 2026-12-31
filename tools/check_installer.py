"""Installs one version into a folder of its own, lets it find the next on a server of this computer, and removes it again:
python check_installer.py <folder with both versions> <folder to install into> <a 12 MP picture> <folder with the first version only>
Both made with tools/make_installer.sh http://127.0.0.1:8123, versions 0.1.0 and 0.1.1. Removing it also removes this user's settings of
rustview and its entry in "Open with": keep a copy of %LOCALAPPDATA%\\rustview, and run rustview.exe --register afterwards."""
import http.server, os, subprocess, sys, tempfile, threading, time, winreg, functools
rel=os.path.abspath(sys.argv[1]); root=os.path.abspath(sys.argv[2]); pic=os.path.abspath(sys.argv[3]); setup=[f for f in os.listdir(sys.argv[4]) if f.endswith("Setup.exe")][0]; setup=os.path.join(os.path.abspath(sys.argv[4]),setup)
bad=[]
def ok(w,t,*m): print(("ok   " if t else "FAIL ")+w,*([] if t else m),flush=True); bad.append(w) if not t else None
def reg(k,n=""):
    try: return winreg.QueryValueEx(winreg.OpenKey(winreg.HKEY_CURRENT_USER,k),n)[0]
    except OSError: return None
seen=[]
class H(http.server.SimpleHTTPRequestHandler):
    def log_message(s,f,*a): seen.append(a[0])
srv=http.server.ThreadingHTTPServer(("127.0.0.1",8123),functools.partial(H,directory=rel)); threading.Thread(target=srv.serve_forever,daemon=True).start()
def wait(f,most=25):
    t=time.time()
    while not f() and time.time()-t<most: time.sleep(.2)
    return bool(f())
exe=root+"\\current\\rustview.exe"; app="Software\\Classes\\Applications\\rustview.exe\\shell\\open\\command"
version=lambda: subprocess.run(["powershell","-NoProfile","-Command",f"(Get-Item '{exe}').VersionInfo.ProductVersion"],capture_output=True,text=True).stdout.strip()
r=subprocess.run([setup,"--silent","--installto",root],timeout=60); ok("installs",r.returncode==0 and wait(lambda: os.path.exists(exe)),r.returncode)
ok("is version 0.1.0",version()=="0.1.0",version()); ok("Open with points to it",wait(lambda: (reg(app) or "").startswith(f'"{exe}"')),reg(app)); ok("can be made the default",reg("Software\\RegisteredApplications","rustview")=="Software\\rustview\\Capabilities" and reg("Software\\rustview\\Capabilities\\FileAssociations",".jxl")=="rustview.picture")
menu=os.path.join(os.environ["APPDATA"],r"Microsoft\Windows\Start Menu\Programs"); ok("is in the start menu",any("rustview" in f.lower() for f in os.listdir(menu)),[f for f in os.listdir(menu) if "rust" in f.lower()])
sys.argv=["x",exe,"."]; from drive import V
v=V(pic); ok("opens a picture","4000" in v.title(),v.title()); ok("fetches the new version",wait(lambda: any(f.endswith("0.1.1-full.nupkg") for f in os.listdir(root+"\\packages"))),seen,os.listdir(root+"\\packages")); time.sleep(.6);
v.close(); ok("0.1.1 is there after closing",wait(lambda: os.path.exists(exe) and version()=="0.1.1",30),version()); time.sleep(1.5)
ok("the package of the old one is gone",[f for f in os.listdir(root+"\\packages") if f.endswith(".nupkg")]==["rustview-app-0.1.1-full.nupkg"],os.listdir(root+"\\packages"))
v=V(pic); ok("and opens the picture","4000" in v.title(),v.title()); time.sleep(1); v.close(); ok("Open with still points to it",(reg(app) or "").startswith(f'"{exe}"'),reg(app)); time.sleep(1)
r=subprocess.run([root+"\\Update.exe","--silent","uninstall"],timeout=60); ok("uninstalls",r.returncode==0 and wait(lambda: not os.path.exists(exe)),r.returncode)
ok("nothing is left in the registry",wait(lambda: reg(app) is None and reg("Software\\RegisteredApplications","rustview") is None and reg("Software\\rustview\\Capabilities","ApplicationName") is None)); ok("nor in the start menu",not any("rustview" in f.lower() for f in os.listdir(menu))); time.sleep(3); print("left in its folder:",os.listdir(root) if os.path.exists(root) else "nothing"); ok("nor are its settings",not os.path.exists(os.path.join(os.environ["LOCALAPPDATA"],"rustview")))
print("asked of the server:",seen); print("PROBLEMS: "+", ".join(bad) if bad else "all good")
