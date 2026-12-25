"""Stands in for cdn.jsdelivr.net, which the web client loads pdf.js from and the recording cannot reach."""
import http.server,ssl,os
R=os.environ['ROOT']+'/'
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(s):
        n=os.path.basename(s.path); f={'pdf.min.mjs':'node_modules/pdfjs-dist/build/pdf.min.mjs','pdf.worker.min.mjs':'node_modules/pdfjs-dist/build/pdf.worker.min.mjs','abcjs-basic-min.js':'node_modules/abcjs/dist/abcjs-basic-min.js'}.get(n)
        if not f: s.send_error(404); return
        b=open(R+f,'rb').read(); s.send_response(200)
        for k,v in (('Content-Type','text/javascript'),('Access-Control-Allow-Origin','*'),('Content-Length',str(len(b)))): s.send_header(k,v)
        s.end_headers(); s.wfile.write(b)
    def log_message(s,*a): pass
h=http.server.ThreadingHTTPServer(('127.0.0.1',8443),H); c=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); c.minimum_version=ssl.TLSVersion.TLSv1_2; c.load_cert_chain('run/c.pem','run/k.pem'); h.socket=c.wrap_socket(h.socket,server_side=True); h.serve_forever()
