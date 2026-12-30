# Temporary: a local copy of GitHub's "latest release" answer, serving the packages just built.
import hashlib, http.server, json, os, sys
root, version = sys.argv[1], sys.argv[2]
os.chdir(root)
files = [f for f in os.listdir(".") if f.startswith("NeatCraft-" + version) and os.path.isfile(f)]
class H(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):
        if self.path != "/latest": return super().do_GET()
        b = json.dumps({"tag_name": "v" + version, "assets": [{"name": f, "browser_download_url": "http://127.0.0.1:8765/" + f, "size": os.path.getsize(f), "digest": "sha256:" + hashlib.sha256(open(f, "rb").read()).hexdigest()} for f in files]}).encode()
        self.send_response(200); self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b)
print("serving", files, flush=True)
http.server.ThreadingHTTPServer(("127.0.0.1", 8765), H).serve_forever()
