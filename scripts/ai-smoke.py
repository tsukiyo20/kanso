#!/usr/bin/env python3
"""Run the native reader against in-process OpenAI and Anthropic test doubles."""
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
    def do_GET(self):
        assert self.path == "/v1/models"
        if anthropic:
            assert self.headers["anthropic-version"] == "2023-06-01"
            assert self.headers["x-api-key"] == "mock-key" and not self.headers["Authorization"]
        else:
            assert self.headers["Authorization"] == "Bearer mock-key" and not self.headers["x-api-key"]
        self.reply({"data": [{"id": "fixture-model"}]})

    def do_POST(self):

        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if anthropic:
            assert self.path == "/v1/messages"
            assert self.headers["anthropic-version"] == "2023-06-01"
            assert self.headers["x-api-key"] == "mock-key" and not self.headers["Authorization"]
            system, text = body["system"], body["messages"][0]["content"]
        else:
            assert self.path == "/v1/chat/completions"
            assert self.headers["Authorization"] == "Bearer mock-key" and not self.headers["x-api-key"]
            system, text = (item["content"] for item in body["messages"])
        assert body["model"] == "fixture-model"
        recap = "recap" in system
        requests.append((recap, text))
        result = "QA recap" if recap else "QA translation"
        self.reply({"content": [{"type": "text", "text": result}]} if anthropic
                   else {"choices": [{"message": {"content": result}}]})

    def reply(self, obj):
        data = json.dumps(obj).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


os.chdir(Path(__file__).resolve().parents[1])
Path(".nsh").mkdir(exist_ok=True)
for anthropic in (False, True):
    requests.clear()
    with tempfile.TemporaryDirectory(dir=".nsh") as temp, HTTPServer(("127.0.0.1", 0), Provider) as api:
        root = Path(temp)
        entry = root / "entry.tsx"
        entry.write_text('import { App } from "kanso/native"; import { mount } from "nsh"; mount(()=> <App/>);')
        config = dict(base_url=f"http://127.0.0.1:{api.server_port}/v1",
                      text_model="", vision_model="", target_lang="English")
        config["api_key"] = "mock-key"
        if anthropic:
            config["preset"] = "anthropic"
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
await app.press("Pretranslate next chapter");
await app.waitUntil(()=>app.texts().some(s=>s.startsWith("Select a model first")));
SWITCH_BACK
await app.waitFor("Detect Models");
await app.press("Detect Models");
await app.waitFor("fixture-model");
await app.press("Text");
await app.press("Vision");
await app.keyboard.press("Escape");
await app.wait(250);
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
    """.replace("SWITCH_BACK", (
                'await app.press("OpenAI compatible"); await app.press("Anthropic");' if anthropic
                else 'await app.press("Anthropic"); await app.press("OpenAI compatible");'
            )))
        finally:
            api.shutdown()
        with sqlite3.connect(root / "kanso.db") as db:
            saved = json.loads(db.execute("SELECT value FROM settings WHERE key='ai_config_v1'").fetchone()[0])
            assert saved["text_model"] == saved["vision_model"] == "fixture-model"
        translation, history = requests
        assert not translation[0] and "By March" in translation[1]
        assert history[0] and "Every winter" in history[1] and "By March" not in history[1]
        print("Verified translation cache and pre-page recap boundary")
