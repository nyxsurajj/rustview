"""Installs one version into a folder of its own, lets it find the next on a server of this computer, and removes it again:
python check_installer.py <folder with both versions> <folder to install into> <a 12 MP picture> <folder with the first version only>
Both made with tools/make_installer.sh http://127.0.0.1:8123, versions 0.1.0 and 0.1.1. It has settings of its own, but there is only one entry in
"Open with" for each user, and that is removed too: run rustview.exe --register afterwards."""
import http.server, os, subprocess, sys, tempfile, threading, time, winreg, functools
HAD=os.path.isdir(os.environ["LOCALAPPDATA"]+"\\rustview")
rel=os.path.abspath(sys.argv[1]); root=os.path.abspath(sys.argv[2]); pic=os.path.abspath(sys.argv[3]); setup=[f for f in os.listdir(sys.argv[4]) if f.endswith("Setup.exe")][0]; setup=os.path.join(os.path.abspath(sys.argv[4]),setup)
REAL=os.environ["LOCALAPPDATA"]; os.environ["LOCALAPPDATA"]=OWN=tempfile.mkdtemp(prefix="rustview-install-")  # settings go with the program: not those of the user
bad=[]
def ok(w,t,*m): print(("ok   " if t else "FAIL ")+w,*([] if t else m),flush=True); bad.append(w) if not t else None
def reg(k,n=""):
    try: return winreg.QueryValueEx(winreg.OpenKey(winreg.HKEY_CURRENT_USER,k),n)[0]
    except OSError: return None
def there(k):
    try: winreg.CloseKey(winreg.OpenKey(winreg.HKEY_CURRENT_USER,k)); return True
    except OSError: return False
KINDS=("jpg","png","cr2","mp4","jxl"); above=lambda k: "Software\\Classes\\SystemFileAssociations\\."+k; verb=lambda k: above(k)+"\\shell\\rustview"; folder="Software\\Classes\\Directory\\shell\\rustview"; before={k: there(above(k)) and not there(verb(k)) for k in KINDS}
def entries(): return all(reg(v)=="Open with rustview" and reg(v+"\\command")==f'"{exe}" "%1"' and reg(v,"NeverDefault")=="" for v in [verb(k) for k in KINDS]+[folder])
def explorer():
    """How often Explorer itself has it on the right button: on a picture, and on a folder."""
    d=tempfile.mkdtemp(prefix="rustview-verbs-"); open(d+"\\a.jpg","wb").write(b"\xff\xd8\xff")
    return subprocess.run(["powershell","-NoProfile","-Command",f"$n=(New-Object -ComObject Shell.Application).Namespace('{d}'); ($n.ParseName('a.jpg').Verbs()|% Name) -join '|'; ($n.Self.Verbs()|% Name) -join '|'"],capture_output=True,text=True,timeout=40).stdout.count("Open with rustview")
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
ok("is on the right button of pictures, videos and folders",wait(entries,8) and explorer()==2,explorer())
menu=os.path.join(os.environ["APPDATA"],r"Microsoft\Windows\Start Menu\Programs"); ok("is in the start menu",any("rustview" in f.lower() for f in os.listdir(menu)),[f for f in os.listdir(menu) if "rust" in f.lower()])
sys.argv=["x",exe,os.path.dirname(rel)+"\\shots"]; kept=(root,REAL); from drive import *; root,REAL=kept  # it has names of its own
def says(v): return [l.split(" says ",1)[1].strip() for l in open(v.trace,encoding="utf8") if " says " in l]
def others(mine):
    """Windows of the program that this script did not open: the one that comes after a restart."""
    found=[]
    @ctypes.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
    def cb(h,_):
        p=W.DWORD(); u.GetWindowThreadProcessId(h,ctypes.byref(p)); c=ctypes.create_unicode_buffer(60); u.GetClassNameW(h,c,60); t=ctypes.create_unicode_buffer(200); u.GetWindowTextW(h,t,200)
        if c.value=="rustview" and p.value not in mine and u.IsWindowVisible(h): found.append((h,t.value))
        return True
    u.EnumWindows(cb,0); return found
def updates(v):
    """The last entry of the list with the three dots."""
    w=Where(v); v.move(300,300,.3); x,y=w["more"]; v.click(x,y); v.shot("u-list"); v.click(x,y-44*w.k,.3)
# by itself: the window was only open for a moment
v=V(pic,.3); ok("opens a picture","4000" in v.title(),v.title()); v.close(); ok("0.1.1 is there a while after it was closed, however short it was open",wait(lambda: os.path.exists(exe) and version()=="0.1.1",40),version(),seen); time.sleep(1.5)
ok("the package of the old one is gone",[f for f in os.listdir(root+"\\packages") if f.endswith(".nupkg")]==["rustview-app-0.1.1-full.nupkg"],os.listdir(root+"\\packages"))
v=V(pic,2.2); ok("it says so, once",says(v)==["Updated to rustview 0.1.1"],says(v)); v.shot("u-updated"); ok("and opens the picture","4000" in v.title(),v.title()); updates(v); ok("asked for, there is nothing newer",wait(lambda: "rustview 0.1.1 is the newest version" in says(v),8),says(v)); v.close(); time.sleep(2.5); ok("Open with still points to it",(reg(app) or "").startswith(f'"{exe}"') and entries(),reg(app))
v=V(pic,2.2); ok("not a second time",says(v)==[],says(v)); v.close(); time.sleep(2.5)
# asked for: from the first version again, with a restart
r=subprocess.run([setup,"--silent","--installto",root],timeout=60); ok("the first version again",wait(lambda: version()=="0.1.0"),version()); [os.remove(root+"\\packages\\"+f) for f in os.listdir(root+"\\packages") if "0.1.1" in f]
v=V(pic,.5); ok("opened, it asks by itself whether to restart",wait(lambda: sum(v.grab().getpixel((5,400)))<40,20)); v.shot("u-ask"); n=len(seen); v.key(0x0D,.2); ok("the window closes",v.p.wait(10)==0); ok("and comes back with the same picture",wait(lambda: any("12mp.jpg" in t for _,t in others(())),30),others(())); ok("as 0.1.1",version()=="0.1.1",version()); [u.PostMessageW(h,0x10,0,0) for h,_ in others(())]; ok("and closes again",wait(lambda: not others(()),8)); time.sleep(3)
r=subprocess.run([root+"\\Update.exe","--silent","uninstall"],timeout=60); ok("uninstalls",r.returncode==0 and wait(lambda: not os.path.exists(exe)),r.returncode)
ok("nothing is left in the registry",wait(lambda: reg(app) is None and reg("Software\\RegisteredApplications","rustview") is None and reg("Software\\rustview\\Capabilities","ApplicationName") is None)); ok("nor of its entries",not there(folder) and all(not there(verb(k)) and there(above(k))==before[k] for k in KINDS),[k for k in KINDS if there(above(k))])
ok("nor in the start menu",not any("rustview" in f.lower() for f in os.listdir(menu))); time.sleep(3); print("left in its folder:",os.listdir(root) if os.path.exists(root) else "nothing"); ok("nor are its settings, and those of the user are as they were",not os.path.exists(os.path.join(os.environ["LOCALAPPDATA"],"rustview")) and os.path.isdir(REAL+"\\rustview")==HAD)
print("asked of the server:",seen); print("PROBLEMS: "+", ".join(bad) if bad else "all good")
