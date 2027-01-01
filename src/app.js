"use strict";

const MODE = document.documentElement.dataset.mode || "phone";
const IS_PHONE = MODE === "phone";
const $ = (id) => document.getElementById(id);

const I18N = {
  id: {
    tabFiles: "File",
    tabNotes: "Pesan",
    connected: "Terhubung",
    reconnecting: "Menyambung…",
    offline: "Terputus",
    sendFiles: IS_PHONE ? "Kirim File dari HP" : "Tambah File",
    sentHeading: "Terkirim ke laptop",
    sentBadge: "Terkirim",
    clearSent: "Bersihkan",
    fromLaptop: IS_PHONE ? "Dari laptop" : "File bersama",
    emptyFiles: IS_PHONE ? "Belum ada file yang dibagikan dari laptop." : "Belum ada file. Tambah file atau tarik ke sini.",
    emptyNotes: "Kirim tautan atau teks cepat antara HP dan laptop.",
    download: "Unduh",
    share: "Bagikan",
    delete: "Hapus",
    copy: "Salin",
    clearAll: "Hapus Semua",
    placeholder: "Tulis pesan atau tautan…",
    senderLaptop: "Laptop",
    senderPhone: "HP",
    copied: "Teks disalin",
    deletedNote: "Pesan dihapus",
    clearedNotes: "Semua pesan dihapus",
    uploadedOne: (name) => `Terkirim ke laptop: ${name}`,
    uploadedMany: (n) => `${n} file terkirim ke laptop`,
    uploadFailed: "Gagal mengirim file",
    sendFailed: "Gagal mengirim pesan",
    endedTitle: "Menunggu laptop…",
    endedSub: "Buka Transfer HP di Luna Land laptop — halaman ini otomatis tersambung kembali tanpa scan QR lagi.",
    retry: "Sambungkan Sekarang",
    dropRelease: "Lepas untuk mengirim file",
    fileCount: (n) => `${n} file`,
    noteCount: (n) => `${n} pesan`,
    pairTitle: "Sesi Transfer",
    pairStart: "Mulai Sesi",
    pairStop: "Tutup Sesi",
    pairIdle: "Belum aktif",
    installTitle: "Pasang Aplikasi Luna Land",
    installSub: "Buka langsung dari layar HP — tanpa Chrome/Safari & tanpa scan ulang.",
    installCta: "Pasang",
    sheetTitle: "Pasang Luna Land di HP",
    sheetIosSub: "iPhone / iPad · Safari",
    sheetAndroidSub: "Android · Chrome / Browser",
    sheetIosSteps: [
      "Tap ikon Bagikan (kotak + panah ke atas) di bilah bawah Safari.",
      "Geser lalu pilih \"Tambah ke Layar Utama\" (Add to Home Screen).",
      "Tap \"Tambah\" di pojok kanan atas — ikon Luna Land langsung terpasang di HP.",
    ],
    sheetAndroidSteps: [
      "Tap tombol menu titik tiga (⋮) di pojok kanan atas browser.",
      "Pilih \"Tambahkan ke Layar Utama\" atau \"Instal aplikasi\".",
      "Tap \"Instal\" — ikon Luna Land langsung muncul di layar HP kayak aplikasi asli.",
    ],
    sheetNote: "Setelah terpasang, cukup buka ikon Luna Land di layar HP — tampil layar penuh tanpa browser & otomatis nyambung tanpa scan QR lagi.",
    sheetDone: "Mengerti",
  },
  en: {
    tabFiles: "Files",
    tabNotes: "Messages",
    connected: "Connected",
    reconnecting: "Reconnecting…",
    offline: "Waiting",
    sendFiles: IS_PHONE ? "Send Files from Phone" : "Add Files",
    sentHeading: "Sent to laptop",
    sentBadge: "Sent",
    clearSent: "Clear",
    fromLaptop: IS_PHONE ? "From laptop" : "Shared files",
    emptyFiles: IS_PHONE ? "No files shared from your laptop yet." : "No files yet. Add files or drop them here.",
    emptyNotes: "Send quick links or text between phone and laptop.",
    download: "Save",
    share: "Share",
    delete: "Delete",
    copy: "Copy",
    clearAll: "Clear All",
    placeholder: "Message or link…",
    senderLaptop: "Laptop",
    senderPhone: "Phone",
    copied: "Copied to clipboard",
    deletedNote: "Message deleted",
    clearedNotes: "All messages cleared",
    uploadedOne: (name) => `Sent to laptop: ${name}`,
    uploadedMany: (n) => `${n} files sent to laptop`,
    uploadFailed: "Upload failed",
    sendFailed: "Could not send message",
    endedTitle: "Waiting for laptop…",
    endedSub: "Open Phone Transfer in Luna Land on your laptop — this page reconnects automatically without scanning QR again.",
    retry: "Reconnect Now",
    dropRelease: "Drop to send files",
    fileCount: (n) => (n === 1 ? "1 file" : `${n} files`),
    noteCount: (n) => (n === 1 ? "1 message" : `${n} messages`),
    pairTitle: "Transfer Session",
    pairStart: "Start Session",
    pairStop: "Close Session",
    pairIdle: "Inactive",
    installTitle: "Install Luna Land App",
    installSub: "Open straight from Home Screen — no Chrome/Safari & no rescanning.",
    installCta: "Install",
    sheetTitle: "Install Luna Land on Phone",
    sheetIosSub: "iPhone / iPad · Safari",
    sheetAndroidSub: "Android · Chrome / Browser",
    sheetIosSteps: [
      "Tap the Share icon (square with upward arrow) at the bottom of Safari.",
      "Scroll and choose \"Add to Home Screen\".",
      "Tap \"Add\" — Luna Land now launches like a native app right from your Home Screen.",
    ],
    sheetAndroidSteps: [
      "Tap the three-dot menu (⋮) in the top-right corner of Chrome.",
      "Choose \"Add to Home screen\" or \"Install app\".",
      "Tap \"Install\" — Luna Land now appears on your Home Screen like a native app.",
    ],
    sheetNote: "Once installed, just tap the Luna Land icon — full-screen with no browser bar and automatic reconnect without scanning QR again.",
    sheetDone: "Got It",
  },
};

const SENT_STORAGE_KEY = `lunaland-sent:${location.pathname}`;
const TIP_DISMISSED_KEY = "lunaland-save-tip-dismissed";

let lang = localStorage.getItem("lunare-lang") || ((navigator.language || "").toLowerCase().startsWith("id") ? "id" : "en");
if (!I18N[lang]) lang = "id";

let activeTab = "files";
let appState = { files: [], notes: [], pairing: null, addresses: [], preferred: null, phonePort: 0 };
let sentHistory = loadSentHistory();
let lastSignature = "";
let failCount = 0;
let sessionClosed = false;
let toastTimer = null;
let deferredInstallPrompt = null;

function isIosDevice() {
  const ua = navigator.userAgent || "";
  return /iPad|iPhone|iPod/.test(ua) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
}

function renderInstallSheet() {
  const ios = isIosDevice();
  const sub = $("sheet-platform");
  const stepsEl = $("sheet-steps");
  if (sub) sub.textContent = ios ? t("sheetIosSub") : t("sheetAndroidSub");
  if (stepsEl) {
    stepsEl.innerHTML = "";
    const steps = ios ? t("sheetIosSteps") : t("sheetAndroidSteps");
    steps.forEach((txt, idx) => {
      const li = document.createElement("li");
      const num = document.createElement("span");
      num.className = "sheet-step-num";
      num.textContent = String(idx + 1);
      const span = document.createElement("span");
      span.textContent = txt;
      li.append(num, span);
      stepsEl.appendChild(li);
    });
  }
}

async function triggerInstallApp() {
  if (deferredInstallPrompt) {
    try {
      deferredInstallPrompt.prompt();
      const choice = await deferredInstallPrompt.userChoice;
      deferredInstallPrompt = null;
      if (choice && choice.outcome === "accepted") {
        const tip = $("save-tip");
        if (tip) tip.hidden = true;
        return;
      }
    } catch {}
  }
  renderInstallSheet();
  const sheet = $("install-sheet");
  if (sheet) sheet.hidden = false;
}

function t(key) {
  return I18N[lang][key];
}

function loadSentHistory() {
  try {
    const raw = sessionStorage.getItem(SENT_STORAGE_KEY);
    const arr = raw ? JSON.parse(raw) : [];
    return Array.isArray(arr) ? arr.slice(0, 15) : [];
  } catch {
    return [];
  }
}

function saveSentHistory() {
  try {
    sessionStorage.setItem(SENT_STORAGE_KEY, JSON.stringify(sentHistory.slice(0, 15)));
  } catch {}
}

function rememberPhoneSession() {
  if (!IS_PHONE) return;
  try {
    localStorage.setItem("lunaland-saved-session", JSON.stringify({
      url: location.href,
      origin: location.origin,
      path: location.pathname,
      savedAt: Date.now(),
    }));
  } catch {}
  const isStandalone = window.matchMedia?.("(display-mode: standalone)")?.matches || window.navigator.standalone;
  const dismissed = localStorage.getItem(TIP_DISMISSED_KEY) === "1";
  const tip = $("save-tip");
  if (tip) {
    tip.hidden = Boolean(isStandalone || dismissed);
  }
}

function formatBytes(bytes) {
  if (!Number.isFinite(bytes) || bytes < 1024) return `${bytes || 0} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let i = 0;
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024;
    i += 1;
  }
  return `${value >= 100 ? value.toFixed(0) : value.toFixed(1)} ${units[i]}`;
}

function extLabel(name) {
  const dot = name.lastIndexOf(".");
  if (dot <= 0 || dot >= name.length - 1) return "FILE";
  const ext = name.slice(dot + 1).replace(/[^a-z0-9]/gi, "").slice(0, 4);
  return ext ? ext.toUpperCase() : "FILE";
}

function showToast(msg, durationMs = 3400) {
  const el = $("toast");
  if (!el) return;
  el.textContent = msg;
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    el.hidden = true;
  }, durationMs);
}

function setConnectionStatus(kind) {
  const pill = $("status-pill");
  const label = $("status-text");
  if (!pill || !label) return;
  pill.classList.remove("reconnecting", "offline");
  if (kind === "ok") {
    label.textContent = t("connected");
  } else if (kind === "reconnecting") {
    pill.classList.add("reconnecting");
    label.textContent = t("reconnecting");
  } else {
    pill.classList.add("offline");
    label.textContent = t("offline");
  }
}

function copyText(text) {
  if (navigator.clipboard && window.isSecureContext) {
    navigator.clipboard.writeText(text).then(() => showToast(t("copied"), 2200)).catch(() => fallbackCopy(text));
    return;
  }
  fallbackCopy(text);
}

function fallbackCopy(text) {
  const ta = document.createElement("textarea");
  ta.value = text;
  ta.setAttribute("readonly", "");
  ta.className = "sr-copy";
  document.body.appendChild(ta);
  ta.select();
  try {
    document.execCommand("copy");
    showToast(t("copied"), 2200);
  } catch {}
  document.body.removeChild(ta);
}

function applyLang(next) {
  lang = I18N[next] ? next : "id";
  localStorage.setItem("lunare-lang", lang);
  document.documentElement.lang = lang;
  $("lang-id").classList.toggle("active", lang === "id");
  $("lang-id").setAttribute("aria-pressed", String(lang === "id"));
  $("lang-en").classList.toggle("active", lang === "en");
  $("lang-en").setAttribute("aria-pressed", String(lang === "en"));

  document.querySelectorAll("[data-i18n]").forEach((el) => {
    const val = I18N[lang][el.dataset.i18n];
    if (typeof val === "string") el.textContent = val;
  });
  $("note-input").placeholder = t("placeholder");
  $("note-send").setAttribute("aria-label", lang === "id" ? "Kirim" : "Send");
  setConnectionStatus(sessionClosed ? "offline" : failCount > 0 ? "reconnecting" : "ok");
  renderSentFiles();
  renderFiles();
  renderNotes(false);
  renderDesktopPair();
  renderInstallSheet();
}

function switchTab(tab) {
  activeTab = tab === "notes" ? "notes" : "files";
  $("tab-files").classList.toggle("active", activeTab === "files");
  $("tab-files").setAttribute("aria-selected", String(activeTab === "files"));
  $("tab-notes").classList.toggle("active", activeTab === "notes");
  $("tab-notes").setAttribute("aria-selected", String(activeTab === "notes"));

  $("pane-files").hidden = sessionClosed || activeTab !== "files";
  $("pane-notes").hidden = sessionClosed || activeTab !== "notes";
  $("note-form").hidden = sessionClosed || activeTab !== "notes";

  if (activeTab === "notes") {
    requestAnimationFrame(() => window.scrollTo({ top: document.body.scrollHeight, behavior: "instant" }));
  }
}

function renderDesktopPair() {
  const card = $("desktop-pair-card");
  if (!card) return;
  if (IS_PHONE) {
    card.hidden = true;
    return;
  }
  card.hidden = false;
  const sub = $("pair-sub");
  const btn = $("pair-toggle");
  if (appState.pairing) {
    const host = appState.preferred || "127.0.0.1";
    sub.textContent = `http://${host}:${appState.phonePort}/${appState.pairing}/`;
    btn.textContent = t("pairStop");
  } else {
    sub.textContent = t("pairIdle");
    btn.textContent = t("pairStart");
  }
}

function renderSentFiles() {
  const section = $("sent-section");
  const list = $("sent-list");
  if (!section || !list) return;
  if (!IS_PHONE || !sentHistory.length) {
    section.hidden = true;
    list.innerHTML = "";
    return;
  }
  section.hidden = false;
  list.innerHTML = "";
  const frag = document.createDocumentFragment();
  sentHistory.forEach((item) => {
    const li = document.createElement("li");
    li.className = "file-row";

    const badge = document.createElement("div");
    badge.className = "file-ext file-ext-sent";
    badge.textContent = "✓";

    const info = document.createElement("div");
    info.className = "file-info";

    const name = document.createElement("span");
    name.className = "file-name";
    name.textContent = item.name;
    name.title = item.name;

    const meta = document.createElement("span");
    meta.className = "file-meta";
    meta.textContent = formatBytes(item.bytes);

    info.append(name, meta);

    const status = document.createElement("span");
    status.className = "sent-pill";
    status.textContent = t("sentBadge");

    li.append(badge, info, status);
    frag.appendChild(li);
  });
  list.appendChild(frag);
}

function renderFiles() {
  const files = appState.files || [];
  const badge = $("files-badge");
  badge.textContent = String(files.length);
  badge.hidden = files.length === 0;

  $("files-meta").textContent = files.length ? t("fileCount")(files.length) : "";
  const list = $("file-list");
  const empty = $("files-empty");
  list.innerHTML = "";

  if (!files.length) {
    list.hidden = true;
    empty.hidden = false;
    return;
  }

  list.hidden = false;
  empty.hidden = true;

  const frag = document.createDocumentFragment();
  for (let i = files.length - 1; i >= 0; i -= 1) {
    const file = files[i];
    const li = document.createElement("li");
    li.className = "file-row";

    const ext = document.createElement("div");
    ext.className = "file-ext";
    ext.textContent = extLabel(file.name);

    const info = document.createElement("div");
    info.className = "file-info";

    const name = document.createElement("span");
    name.className = "file-name";
    name.textContent = file.name;
    name.title = file.name;

    const meta = document.createElement("span");
    meta.className = "file-meta";
    meta.textContent = formatBytes(file.bytes);

    info.append(name, meta);

    const actions = document.createElement("div");
    actions.className = "file-actions";

    const dl = document.createElement("a");
    dl.className = "dl-pill";
    dl.href = `api/files/${encodeURIComponent(file.id)}`;
    dl.download = file.name;
    dl.textContent = t("download");
    actions.appendChild(dl);

    if (!IS_PHONE) {
      if (appState.pairing && file.shared_with !== appState.pairing) {
        const shareBtn = document.createElement("button");
        shareBtn.type = "button";
        shareBtn.className = "dl-pill";
        shareBtn.textContent = t("share");
        shareBtn.onclick = () => apiJson(`api/files/${encodeURIComponent(file.id)}`, "PUT").then(refreshState);
        actions.appendChild(shareBtn);
      }
      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.className = "dl-pill dl-pill-danger";
      delBtn.textContent = t("delete");
      delBtn.onclick = () => apiJson(`api/files/${encodeURIComponent(file.id)}`, "DELETE").then(refreshState);
      actions.appendChild(delBtn);
    }

    li.append(ext, info, actions);
    frag.appendChild(li);
  }
  list.appendChild(frag);
}

function renderNotes(scrollBottom) {
  const notes = appState.notes || [];
  const badge = $("notes-badge");
  badge.textContent = String(notes.length);
  badge.hidden = notes.length === 0;

  const bar = $("notes-bar");
  const meta = $("notes-meta");
  if (bar && meta) {
    bar.hidden = notes.length === 0;
    meta.textContent = notes.length ? t("noteCount")(notes.length) : "";
  }

  const list = $("note-list");
  const empty = $("notes-empty");
  list.innerHTML = "";

  if (!notes.length) {
    empty.hidden = false;
    return;
  }
  empty.hidden = true;

  const frag = document.createDocumentFragment();
  notes.forEach((note, idx) => {
    const isMe = IS_PHONE ? Boolean(note.incoming) : !note.incoming;
    const prev = idx > 0 ? notes[idx - 1] : null;
    const prevSame = prev && (IS_PHONE ? Boolean(prev.incoming) === isMe : !prev.incoming === isMe);

    const wrap = document.createElement("div");
    wrap.className = `msg-wrap ${isMe ? "me" : "peer"}`;

    if (!prevSame) {
      const sender = document.createElement("span");
      sender.className = "msg-sender";
      sender.textContent = note.incoming ? t("senderPhone") : t("senderLaptop");
      wrap.appendChild(sender);
    }

    const bubble = document.createElement("button");
    bubble.type = "button";
    bubble.className = "msg-bubble";
    bubble.textContent = note.text;
    bubble.onclick = () => copyText(note.text);
    wrap.appendChild(bubble);

    const tools = document.createElement("div");
    tools.className = "msg-tools";

    const copyBtn = document.createElement("button");
    copyBtn.type = "button";
    copyBtn.className = "msg-tool-btn";
    copyBtn.textContent = t("copy");
    copyBtn.onclick = () => copyText(note.text);
    tools.appendChild(copyBtn);

    if (note.id) {
      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.className = "msg-tool-btn msg-tool-del";
      delBtn.textContent = t("delete");
      delBtn.onclick = () => deleteNote(note.id);
      tools.appendChild(delBtn);
    }

    wrap.appendChild(tools);
    frag.appendChild(wrap);
  });
  list.appendChild(frag);

  if (scrollBottom && activeTab === "notes") {
    requestAnimationFrame(() => window.scrollTo({ top: document.body.scrollHeight, behavior: "smooth" }));
  }
}

let uploadHideTimer = null;
let refreshInFlight = false;

async function apiJson(path, method = "GET", body) {
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), 4500);
  const opts = { method, cache: "no-store", headers: {}, signal: ctrl.signal };
  if (body !== undefined) {
    opts.headers["Content-Type"] = "application/json";
    opts.body = JSON.stringify(body);
  }
  try {
    const res = await fetch(path, opts);
    if (!res.ok) {
      const err = new Error((await res.text()) || `HTTP ${res.status}`);
      err.status = res.status;
      throw err;
    }
    return res.status === 204 ? null : res.json();
  } finally {
    clearTimeout(timer);
  }
}

async function deleteNote(id) {
  try {
    await apiJson(`api/notes/${encodeURIComponent(id)}`, "DELETE");
    showToast(t("deletedNote"), 2000);
    lastSignature = "";
    await refreshState();
  } catch (err) {
    showToast(err.message || t("sendFailed"));
  }
}

async function clearAllNotes() {
  try {
    await apiJson("api/notes", "DELETE");
    showToast(t("clearedNotes"), 2000);
    lastSignature = "";
    await refreshState();
  } catch (err) {
    showToast(err.message || t("sendFailed"));
  }
}

function uploadOne(file) {
  return new Promise((resolve, reject) => {
    const card = $("upload-card");
    const nameEl = $("upload-name");
    const pctEl = $("upload-pct");
    const bar = $("upload-bar");

    card.hidden = false;
    nameEl.textContent = file.name;
    pctEl.textContent = "0%";
    bar.value = 0;

    const xhr = new XMLHttpRequest();
    xhr.open("POST", "api/files");
    xhr.setRequestHeader("X-Lunare-Filename", encodeURIComponent(file.name));
    if (!IS_PHONE && appState.pairing) {
      xhr.setRequestHeader("X-Lunare-Share", "yes");
    }
    xhr.upload.onprogress = (ev) => {
      if (ev.lengthComputable && ev.total > 0) {
        const pct = Math.min(100, Math.round((ev.loaded / ev.total) * 100));
        pctEl.textContent = `${pct}%`;
        bar.value = pct;
      }
    };
    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) {
        pctEl.textContent = "100%";
        bar.value = 100;
        let parsed = null;
        try {
          parsed = JSON.parse(xhr.responseText);
        } catch {}
        resolve(parsed || { name: file.name, bytes: file.size });
      } else {
        reject(new Error(xhr.responseText || `HTTP ${xhr.status}`));
      }
    };
    xhr.onerror = () => reject(new Error(t("uploadFailed")));
    xhr.send(file);
  });
}

async function uploadBatch(fileList) {
  const list = Array.from(fileList || []);
  if (!list.length) return;
  if (uploadHideTimer) {
    clearTimeout(uploadHideTimer);
    uploadHideTimer = null;
  }
  const uploaded = [];
  try {
    for (const file of list) {
      const res = await uploadOne(file);
      uploaded.push({
        name: res?.name || file.name,
        bytes: typeof res?.bytes === "number" ? res.bytes : file.size,
      });
    }
    if (IS_PHONE && uploaded.length) {
      sentHistory = [...uploaded.reverse(), ...sentHistory].slice(0, 15);
      saveSentHistory();
      renderSentFiles();
    }
    if (uploaded.length === 1) {
      showToast(t("uploadedOne")(uploaded[0].name), 4000);
    } else if (uploaded.length > 1) {
      showToast(t("uploadedMany")(uploaded.length), 4000);
    }
    lastSignature = "";
    await refreshState();
  } catch (err) {
    showToast(err.message || t("uploadFailed"), 4000);
  } finally {
    uploadHideTimer = setTimeout(() => {
      $("upload-card").hidden = true;
      uploadHideTimer = null;
    }, 550);
  }
}

async function refreshState() {
  if (refreshInFlight) return;
  refreshInFlight = true;
  try {
    const data = await apiJson("api/state");
    failCount = 0;
    if (sessionClosed) {
      sessionClosed = false;
      $("session-ended").hidden = true;
      switchTab(activeTab);
    }
    setConnectionStatus("ok");

    const sig = JSON.stringify([data.files, data.notes, data.pairing]);
    if (sig === lastSignature) return;

    const hadNotes = (appState.notes || []).length;
    appState = data;
    lastSignature = sig;

    renderDesktopPair();
    renderFiles();
    renderNotes((data.notes || []).length > hadNotes);
  } catch (err) {
    if (err.status === 404) {
      sessionClosed = true;
      setConnectionStatus("offline");
      $("session-ended").hidden = false;
      $("pane-files").hidden = true;
      $("pane-notes").hidden = true;
      $("note-form").hidden = true;
      return;
    }
    failCount += 1;
    setConnectionStatus(failCount >= 3 ? "offline" : "reconnecting");
  } finally {
    refreshInFlight = false;
  }
}

function updateSendBtn() {
  const btn = $("note-send");
  const input = $("note-input");
  if (btn && input) {
    btn.disabled = input.value.trim().length === 0;
  }
}

$("lang-id").addEventListener("click", () => applyLang("id"));
$("lang-en").addEventListener("click", () => applyLang("en"));
$("tab-files").addEventListener("click", () => switchTab("files"));
$("tab-notes").addEventListener("click", () => switchTab("notes"));
$("status-pill").addEventListener("click", () => {
  lastSignature = "";
  refreshState();
});
$("retry-btn").addEventListener("click", () => {
  lastSignature = "";
  refreshState();
});
$("install-btn")?.addEventListener("click", triggerInstallApp);
$("sheet-done")?.addEventListener("click", () => {
  const sheet = $("install-sheet");
  if (sheet) sheet.hidden = true;
});
$("install-sheet")?.addEventListener("click", (e) => {
  if (e.target === $("install-sheet")) {
    $("install-sheet").hidden = true;
  }
});
$("save-tip-close")?.addEventListener("click", () => {
  localStorage.setItem(TIP_DISMISSED_KEY, "1");
  $("save-tip").hidden = true;
});
window.addEventListener("beforeinstallprompt", (e) => {
  e.preventDefault();
  deferredInstallPrompt = e;
  const tip = $("save-tip");
  if (tip && IS_PHONE) tip.hidden = false;
});
window.addEventListener("appinstalled", () => {
  deferredInstallPrompt = null;
  const tip = $("save-tip");
  if (tip) tip.hidden = true;
});
$("clear-sent")?.addEventListener("click", () => {
  sentHistory = [];
  saveSentHistory();
  renderSentFiles();
});
$("clear-notes-btn")?.addEventListener("click", clearAllNotes);

$("pair-toggle")?.addEventListener("click", () => {
  apiJson("api/pair", appState.pairing ? "DELETE" : "POST")
    .then(() => {
      lastSignature = "";
      refreshState();
    })
    .catch((err) => showToast(err.message));
});

$("file-input").addEventListener("change", (e) => {
  uploadBatch(e.target.files);
  e.target.value = "";
});

$("note-input").addEventListener("input", updateSendBtn);

$("note-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const input = $("note-input");
  const text = input.value.trim();
  if (!text) return;
  const btn = $("note-send");
  btn.disabled = true;
  try {
    await apiJson("api/notes", "POST", { text });
    input.value = "";
    lastSignature = "";
    await refreshState();
  } catch (err) {
    showToast(err.message || t("sendFailed"));
  } finally {
    updateSendBtn();
  }
});

let dragDepth = 0;
window.addEventListener("dragenter", (e) => {
  if (!e.dataTransfer || !Array.from(e.dataTransfer.types || []).includes("Files")) return;
  e.preventDefault();
  dragDepth += 1;
  $("drop-overlay").hidden = false;
});
window.addEventListener("dragover", (e) => {
  if (dragDepth > 0) e.preventDefault();
});
window.addEventListener("dragleave", () => {
  dragDepth = Math.max(0, dragDepth - 1);
  if (dragDepth === 0) $("drop-overlay").hidden = true;
});
window.addEventListener("drop", (e) => {
  e.preventDefault();
  dragDepth = 0;
  $("drop-overlay").hidden = true;
  if (e.dataTransfer?.files?.length) {
    switchTab("files");
    uploadBatch(e.dataTransfer.files);
  }
});

document.addEventListener("visibilitychange", () => {
  if (!document.hidden) {
    lastSignature = "";
    refreshState();
  }
});

if ("serviceWorker" in navigator) {
  navigator.serviceWorker.register("sw.js").catch(() => {});
}
rememberPhoneSession();
applyLang(lang);
switchTab("files");
updateSendBtn();
refreshState();
setInterval(refreshState, 2200);
