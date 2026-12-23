import hashlib
import json
import pathlib
import queue
import subprocess
import tempfile
import threading
import urllib.error
import urllib.parse
import urllib.request


def request(base, path, method="GET", data=None, headers=None, status=200):
    req = urllib.request.Request(base + path, data=data, headers=headers or {}, method=method)
    try:
        response = urllib.request.urlopen(req, timeout=8)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        body = response.read()
        assert response.status == status, (response.status, status, path, body[:220])
        return body, response.headers


def smoke(executable, directory):
    app = subprocess.Popen(
        [executable, "--headless", "--desktop-port", "0", "--data-dir", directory],
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
    )
    output = queue.Queue()

    def collect_url():
        output.put(app.stdout.readline().strip())

    threading.Thread(target=collect_url, daemon=True).start()
    try:
        line = output.get(timeout=15)
        assert line.startswith("Luna Land: "), (line, app.poll())
        desktop = line.split(": ", 1)[1]
        assert b'data-mode="desktop"' in request(desktop, "")[0]
        assert b":root" in request(desktop, "style.css")[0]
        assert b"uploadOne" in request(desktop, "app.js")[0]
        assert b'"Luna Land"' in request(desktop, "manifest.json")[0]
        request(desktop, "api/pair", "POST", status=204)
        state = json.loads(request(desktop, "api/state")[0])
        phone = f"http://127.0.0.1:{state['phonePort']}/{state['pairing']}/"
        assert b'data-mode="phone"' in request(phone, "")[0]
        if state["preferred"]:
            assert b"<svg" in request(desktop, "api/qr/" + state["preferred"])[0]
            matrix = json.loads(request(desktop, "api/matrix/" + state["preferred"])[0])
            assert int(len(matrix) ** 0.5) ** 2 == len(matrix) and set(matrix) == {True, False}

        outgoing = bytes(range(256)) * 32768
        headers = {"X-Lunare-Filename": urllib.parse.quote("Kuliah é.bin"), "X-Lunare-Share": "yes"}
        sent = json.loads(request(desktop, "api/files", "POST", outgoing, headers, 201)[0])
        result, attachment = request(phone, "api/files/" + sent["id"])
        assert hashlib.sha256(result).digest() == hashlib.sha256(outgoing).digest()
        assert "%C3%A9" in attachment["Content-Disposition"]
        partial, _ = request(phone, "api/files/" + sent["id"], headers={"Range": "bytes=11-35"}, status=206)
        assert partial == outgoing[11:36]

        incoming = b"example-from-a-phone"
        received = json.loads(request(phone, "api/files", "POST", incoming, {"X-Lunare-Filename": "phone.bin"}, 201)[0])
        assert received["incoming"] and request(desktop, "api/files/" + received["id"])[0] == incoming
        request(phone, "api/files/" + received["id"], status=404)
        request(desktop, "api/files/" + received["id"], "PUT", status=204)
        assert request(phone, "api/files/" + received["id"])[0] == incoming
        request(desktop, "api/files/" + received["id"], "DELETE", status=204)
        request(phone, "api/files/" + received["id"], status=404)
        json_headers = {"Content-Type": "application/json"}
        request(phone, "api/notes", "POST", b'{"text":"Halo dari HP"}', json_headers, 204)
        request(desktop, "api/notes", "POST", b'{"text":"Halo dari laptop"}', json_headers, 204)
        notes = json.loads(request(phone, "api/state")[0])["notes"]
        assert len(notes) == 2 and all("id" in n for n in notes)
        request(phone, "api/notes/" + notes[0]["id"], "DELETE", status=204)
        assert len(json.loads(request(desktop, "api/state")[0])["notes"]) == 1
        request(desktop, "api/notes", "DELETE", status=204)
        assert len(json.loads(request(phone, "api/state")[0])["notes"]) == 0
        assert b"battery" in request(desktop, "api/devices")[0]
        request(desktop, "api/pair", "DELETE", status=204)
        if state["preferred"]:
            request(desktop, "api/matrix/" + state["preferred"], status=404)
        request(phone, "api/state", status=404)
        request(phone, "api/files/" + sent["id"], status=404)
        print("PASS: desktop, phone, QR, bidirectional files and text, sharing, Range, SHA-256, and session revocation.")
    finally:
        app.terminate()
        app.wait(timeout=10)


if __name__ == "__main__":
    executable = pathlib.Path(__file__).resolve().parents[1] / "target" / "release" / "Luna Land.exe"
    with tempfile.TemporaryDirectory(prefix="lunare-test-") as temp:
        smoke(executable, temp)
