// Membaca dan mengisi formulir LIVE yang sedang terlihat di halaman TikTok. Dijalankan hanya atas isian pengguna.
// Halamannya tidak punya kontrak tetap, jadi isian dikenali dari namanya, bukan dari letak atau nama kelasnya.
async (task, wanted) => {
  const TITLE = /\b(title|judul)\b/i;
  const TOPIC = /\b(topics?|topik|categor(y|ies)|kategori)\b/i;
  const wait = (ms) => new Promise((done) => setTimeout(done, ms));
  const text = (e) => (e.innerText || e.textContent || "").replace(/\s+/g, " ").trim();
  const visible = (e) => {
    const r = e.getBoundingClientRect();
    const s = getComputedStyle(e);
    return r.width > 4 && r.height > 4 && s.visibility !== "hidden" && s.display !== "none";
  };
  const value = (e) => (e.isContentEditable ? text(e) : e.value ?? "").trim();

  // Semua nama yang melekat pada sebuah isian: atributnya sendiri, labelnya, lalu tulisan tepat di dekatnya.
  const names = (e) => {
    const own = ["placeholder", "aria-label", "name", "id", "data-e2e", "data-placeholder"].map((a) => e.getAttribute(a) || "");
    const ids = (e.getAttribute("aria-labelledby") || "").split(" ").filter(Boolean).map((id) => document.getElementById(id));
    const labels = [...(e.labels || []), ...ids].filter(Boolean).map(text);
    return [...own, ...labels].map((s) => s.replace(/[_-]+/g, " ").replace(/([a-z])([A-Z])/g, "$1 $2"));
  };
  const nearby = (e) => {
    // Naik sedikit saja, dan berhenti begitu wadahnya memuat isian lain.
    for (let up = e.parentElement, i = 0; up && i < 4; up = up.parentElement, i++) {
      if (up.querySelectorAll("input,textarea,select,[contenteditable=true],[role=combobox]").length > 1) return "";
      const t = text(up).replace(text(e), "").trim();
      if (t) return t.slice(0, 60);
    }
    return "";
  };
  const find = (query, what) => {
    const all = [...document.querySelectorAll(query)].filter(visible);
    return all.find((e) => names(e).some((n) => what.test(n))) || all.find((e) => what.test(nearby(e)));
  };
  const titleBox = () => find("input:not([type]),input[type=text],textarea,[contenteditable=true]", TITLE);
  const topicBox = () =>
    find("select,[role=combobox],[aria-haspopup],input", TOPIC) ||
    [...document.querySelectorAll("button,[role=button],[data-e2e]")]
      .filter((e) => visible(e) && text(e).length < 60 && (TOPIC.test(text(e)) || names(e).some((n) => TOPIC.test(n))))
      .sort((a, b) => text(a).length - text(b).length)[0];

  const type = (e, s) => {
    e.focus();
    if (e.isContentEditable) {
      getSelection().selectAllChildren(e);
      document.execCommand("insertText", false, s);
      return;
    }
    const kind = e instanceof HTMLTextAreaElement ? HTMLTextAreaElement : HTMLInputElement;
    Object.getOwnPropertyDescriptor(kind.prototype, "value").set.call(e, s);
    e.dispatchEvent(new Event("input", { bubbles: true }));
    e.dispatchEvent(new Event("change", { bubbles: true }));
  };

  const CHOICES =
    "[role=option],[role=menuitem],[role=menuitemradio],[role=radio],[role=treeitem],li,label,button,[class*=option i],[class*=item i]";
  const choices = () =>
    [...document.querySelectorAll(CHOICES)].filter((e) => {
      const t = text(e);
      return t && t.length <= 60 && visible(e) && !e.querySelector(CHOICES);
    });
  const press = (e) => {
    for (const kind of ["pointerdown", "mousedown", "pointerup", "mouseup"]) {
      e.dispatchEvent(new (kind.startsWith("p") ? PointerEvent : MouseEvent)(kind, { bubbles: true, cancelable: true }));
    }
    e.click();
  };

  // Membuka daftar topik, lalu mengenali pilihannya sebagai kelompok terbesar yang baru muncul.
  const open = async (box) => {
    const listed = document.getElementById(box.getAttribute("aria-controls") || box.getAttribute("aria-owns") || "");
    const before = new Set(listed && visible(listed) ? [] : choices());
    if (!(listed && visible(listed))) press(box);
    for (let i = 0; i < 20; i++) {
      await wait(100);
      const groups = new Map();
      for (const e of choices().filter((e) => !before.has(e) && !box.contains(e))) {
        const key = `${e.tagName} ${e.getAttribute("role")}`;
        groups.set(key, [...(groups.get(key) || []), e]);
      }
      const [key, items] = [...groups].sort((a, b) => b[1].length - a[1].length)[0] || [];
      if (items) {
        const same = (e) => `${e.tagName} ${e.getAttribute("role")}` === key && !before.has(e) && !box.contains(e);
        let scroller = items[0].parentElement;
        while (scroller && !(scroller.scrollHeight > scroller.clientHeight + 4 && /auto|scroll/.test(getComputedStyle(scroller).overflowY))) {
          scroller = scroller.parentElement;
        }
        const popup = items[0].closest("[role=dialog],[role=listbox],[role=menu]") || scroller || items[0].parentElement;
        const inPopup = [...(popup.parentElement || popup).querySelectorAll("input")].find((e) => visible(e) && e !== titleBox());
        const search = box.matches("input") ? box : box.querySelector("input") || inPopup;
        return { items: () => choices().filter(same), scroller, search };
      }
    }
    return null;
  };
  const close = async (box, list) => {
    const target = document.activeElement || box;
    target.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", code: "Escape", keyCode: 27, bubbles: true }));
    await wait(200);
    if (list.items().length) press(box);
  };
  // Daftar panjang sering baru dimuat saat digulir, jadi digulir sampai tidak ada nama baru.
  const walk = async (list, visit) => {
    const seen = new Map();
    const end = Date.now() + 8000;
    if (list.scroller) list.scroller.scrollTop = 0;
    // Di ujung daftar ditunggu lebih lama, karena bagian berikutnya mungkin sedang diambil dari jaringan.
    for (let still = 0; still < 6 && Date.now() < end; ) {
      const size = seen.size;
      for (const e of list.items()) {
        if (visit && visit(e)) return e;
        seen.set(text(e), true);
      }
      still = seen.size > size ? 0 : still + 1;
      if (!list.scroller) break;
      list.scroller.scrollTop += Math.max(40, list.scroller.clientHeight * 0.8);
      await wait(120);
    }
    return visit ? null : [...seen.keys()];
  };
  const shown = (box) => (box instanceof HTMLSelectElement ? text(box.selectedOptions[0] || box) : value(box) || text(box));

  const title = titleBox();
  const topic = topicBox();
  if (task === "title" && title) {
    type(title, wanted);
    await wait(150);
  }
  let topics = null;
  let search = false;
  if ((task === "topics" || task === "topic") && topic instanceof HTMLSelectElement) {
    topics = [...topic.options].filter((o) => o.value && !o.disabled).map(text);
    const option = [...topic.options].find((o) => text(o) === wanted);
    if (task === "topic" && option) {
      topic.value = option.value;
      topic.dispatchEvent(new Event("change", { bubbles: true }));
    }
  } else if ((task === "topics" || task === "topic") && topic) {
    const list = await open(topic);
    if (list) {
      search = !!list.search;
      if (list.search && wanted) {
        type(list.search, wanted);
        await wait(900);
      }
      if (task === "topics") {
        topics = await walk(list);
        if (list.search && wanted) type(list.search, "");
        await close(topic, list);
      } else {
        const hit = await walk(list, (e) => text(e) === wanted);
        if (hit) press(hit);
        else await close(topic, list);
      }
      await wait(250);
    }
  }
  return {
    title: title ? value(titleBox() || title) : null,
    limit: title && title.maxLength > 0 ? title.maxLength : null,
    topic: topic ? shown(topicBox() || topic) : null,
    topics,
    search,
  };
}
