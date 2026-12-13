#!/usr/bin/env python3
"""Run the native reader against an in-process OpenAI-compatible test double."""
import json
import os
import sqlite3
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

requests = []


class Provider(BaseHTTPRequestHandler):
    def do_POST(self):
        assert self.path == "/v1/chat/completions"
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        system, text = (item["content"] for item in body["messages"])
        recap = "recap" in system
        requests.append((recap, text))
        result = "QA recap" if recap else "QA translation"
        data = json.dumps({"choices": [{"message": {"content": result}}]}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


os.chdir(Path(__file__).resolve().parents[1])
Path(".nsh").mkdir(exist_ok=True)
with tempfile.TemporaryDirectory(dir=".nsh") as temp, HTTPServer(("127.0.0.1", 0), Provider) as api:
    root = Path(temp)
    entry = root / "entry.tsx"
    entry.write_text('import { App } from "kanso/native"; import { mount } from "nsh"; mount(()=> <App/>);')
    config = dict(base_url=f"http://127.0.0.1:{api.server_port}/v1",
                  text_model="mock", vision_model="mock", target_lang="English")
    with sqlite3.connect(root / "kanso.db") as db:
        db.execute("CREATE TABLE settings(key TEXT PRIMARY KEY NOT NULL,value TEXT NOT NULL)")
        db.execute("INSERT INTO settings VALUES('ai_config_v1',?)", (json.dumps(config),))
    db.close()
    threading.Thread(target=api.serve_forever, daemon=True).start()
    try:
        subprocess.run(["nsh", "test", str(entry)], check=True, text=True,
                       env=dict(os.environ, KANSO_DATA_DIR=str(root.resolve())), input="""
await app.waitFor("Add five offline sample stories");
await app.press("Add five offline sample stories");
await app.waitFor("A Map of Quiet Places");
await app.wait(400);
await app.press("Start Reading");
await app.waitFor("Chapter 1 The Orchard");
await app.press("AI");
await app.press("Recap");
await app.waitUntil(()=>app.texts().some(s=>s.startsWith("No earlier text")));
await app.press("Pretranslate next chapter");
await app.waitFor("Next chapter translation is ready");
await app.press("Next Page");
await app.waitFor("Chapter 2 Spring");
await app.press("AI");
await app.press("Translated");
await app.waitFor("QA translation");
await app.press("Recap");
await app.waitFor("QA recap");
""")
    finally:
        api.shutdown()
    translation, history = requests
    assert not translation[0] and "By March" in translation[1]
    assert history[0] and "Every winter" in history[1] and "By March" not in history[1]
    print("Verified translation cache and pre-page recap boundary")
