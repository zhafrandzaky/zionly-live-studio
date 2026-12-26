// Menekan tombol moderasi yang terlihat di halaman resmi TikTok, satu tindakan untuk satu klik pengguna di Zionly.
// Halamannya tidak punya kontrak tetap, jadi tombol dikenali dari namanya, bukan dari letak atau nama kelasnya.
async (task, { name = "", handle = "", length = "", standing = "Muted", undo = false }) => {
  const WORDS = {
    Muted: {
      add: /^(mute|bisukan|senyapkan)( (user|viewer|account|pengguna|penonton|akun))?$/i,
      undo: /^(unmute|bunyikan|suarakan|(batal(kan)?|berhenti) (bisu(kan)?|membisukan|senyap(kan)?|menyenyapkan))\b/i,
      list: /^(muted (accounts|users|viewers)|(akun|pengguna|penonton) yang di(bisukan|senyapkan))\b/i,
      done: /\b(muted|dibisukan|disenyapkan)\b/i,
    },
    Blocked: {
      add: /^(block|blokir)( (user|viewer|account|pengguna|penonton|akun))?$/i,
      undo: /^(unblock|buka blokir|batal(kan)? (blokir|pemblokiran)|berhenti memblokir)\b/i,
      list: /^(blocked (accounts|users|viewers)|(akun|pengguna|penonton) yang diblokir)\b/i,
      done: /\b(blocked|diblokir)\b/i,
    },
    Moderator: {
      add: /^((add|set|assign|make)( as)?( an?)? moderator|(tambah(kan)?|jadikan|tetapkan)( sebagai)? moderator)$/i,
      undo: /^(remove|hapus|copot)\b/i,
      list: /^moderators?\b/i,
      done: /\b(added as|now) (a )?moderator|(menjadi|sebagai) moderator\b/i,
    },
  };
  const MORE = /^(more( options| actions)?|user more|lainnya|selengkapnya|opsi lainnya|\.{3}|…|⋯)$/i;
  const SETTINGS = /^(live |chat )?(settings|pengaturan|setelan)( live| chat)?$/i;
  const MODERATION = /^(moderation settings|(pengaturan|setelan) moderasi)\b/i;
  const LENGTH = /^(mute duration|durasi (bisu|bisukan|senyap|pembisuan))\b/i;
  const CONFIRM = /^(confirm|konfirmasi|yes|ya|ok|oke)$/i;
  const SPAN = /\d+\s*(s|secs?|seconds?|m|mins?|minutes?|h|hrs?|hours?|days?|detik|dtk|menit|mnt|jam|hari)\b|\b(live|permanent(ly)?|permanen|forever|always|selamanya|seterusnya)\b/i;
  const BUTTONS = "button,a,[role=button],[role=menuitem],[role=option],[role=radio],[role=menuitemradio],[role=tab],[tabindex],li,label,div,span,p";

  const words = WORDS[standing];
  const account = handle.toLowerCase();
  const wait = (ms) => new Promise((done) => setTimeout(done, ms));
  const text = (e) => (e.innerText || e.textContent || "").replace(/\s+/g, " ").trim();
  const visible = (e) => {
    const r = e.getBoundingClientRect();
    const s = getComputedStyle(e);
    return r.width > 2 && r.height > 2 && s.visibility !== "hidden" && s.display !== "none";
  };
  const names = (e) => [
    text(e),
    ...["aria-label", "title", "data-e2e"].map((a) => (e.getAttribute(a) || "").replace(/[_-]+/g, " ").trim()),
  ];
  // Yang terdalam didahulukan, supaya yang ditekan tombolnya, bukan wadah di sekelilingnya.
  const labelled = (what, root = document) => {
    const all = [...root.querySelectorAll(BUTTONS)].filter((e) => names(e).some((n) => n && n.length < 80 && what.test(n)) && visible(e));
    return all.filter((e) => !all.some((o) => o !== e && e.contains(o)));
  };
  const button = (e) => e.closest("button,a,[role=button],[role=menuitem],[role=option],[role=radio],label,li") || e;
  const press = (e) => {
    for (const kind of ["pointerdown", "mousedown", "pointerup", "mouseup"]) {
      e.dispatchEvent(new (kind.startsWith("p") ? PointerEvent : MouseEvent)(kind, { bubbles: true, cancelable: true }));
    }
    e.click();
  };
  const until = async (look, ms) => {
    for (const end = Date.now() + ms; ; await wait(100)) {
      const found = look();
      if (found || Date.now() > end) return found || null;
    }
  };
  const escape = () =>
    (document.activeElement || document.body).dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", code: "Escape", keyCode: 27, bubbles: true }),
    );
  // Tautan nama tidak boleh memindahkan halaman LIVE.
  const stay = (e) => e.target.closest?.("a[href]") && e.preventDefault();
  const scan = () => new Set([...document.querySelectorAll("*")].filter(visible));

  const accountOf = (root) => {
    const all = [root, ...root.querySelectorAll("*")];
    const links = all.map((a) => /\/@([\w.]+)/.exec(a.getAttribute("href") || ""));
    // Dibaca per potongan, karena tulisan yang bersebelahan bisa menyambung menjadi satu kata.
    const written = () => all.filter((e) => !e.children.length).map((e) => /^@([\w.]+)$/.exec(text(e)));
    return (links.find(Boolean) || written().find(Boolean) || [])[1]?.toLowerCase() || "";
  };

  const scroller = (e) => {
    while (e && !(e.scrollHeight > e.clientHeight + 4 && /auto|scroll/.test(getComputedStyle(e).overflowY))) e = e.parentElement;
    return e;
  };
  // Daftar komentar. Tulisan penonton di dalamnya tidak boleh dikira jawaban dari TikTok.
  let feed = null;
  const outside = (e) => !feed?.contains(e) && !e.closest("[data-e2e*=chat],[data-e2e*=message]");

  // Bilah pengaturan di panel chat, lalu salah satu bagiannya.
  const section = async (what) => {
    let hit = labelled(what)[0];
    if (!hit) {
      if (!labelled(MODERATION)[0]) {
        const gear = await until(() => labelled(SETTINGS).at(-1), 4000);
        if (!gear) return null;
        press(button(gear));
      }
      const entry = await until(() => labelled(what)[0] || labelled(MODERATION)[0], 2500);
      if (!entry) return null;
      hit = labelled(what)[0];
      if (!hit) {
        press(button(entry));
        hit = await until(() => labelled(what)[0], 2500);
      }
    }
    return hit;
  };

  // Setiap baris daftar dikenali dari tombol pembatalnya.
  const rows = () =>
    labelled(words.undo).map((b) => {
      let row = b.parentElement;
      while (row.parentElement && !text(row).replace(text(b), "").trim()) row = row.parentElement;
      const lines = (row.innerText || "").split("\n").map((s) => s.trim()).filter((s) => s && s !== text(b));
      const who = accountOf(row);
      return { b, name: lines.find((l) => !l.startsWith("@")) || who, handle: who };
    });
  const walk = async (visit) => {
    const seen = new Map();
    await until(() => rows().length, 2500);
    for (let still = 0, end = Date.now() + 6000; still < 5 && Date.now() < end; await wait(120)) {
      const now = rows();
      const size = seen.size;
      for (const r of now) {
        if (visit?.(r)) return r;
        seen.set(r.handle || r.name, { name: r.name, handle: r.handle });
      }
      still = seen.size > size ? 0 : still + 1;
      const box = scroller(now.at(-1)?.b);
      if (!box) break;
      box.scrollTop += Math.max(40, box.clientHeight * 0.8);
    }
    return visit ? null : [...seen.values()];
  };

  // Sesudah sebuah tindakan ditekan: TikTok bisa meminta lamanya, meminta kepastian, atau langsung menjalankannya.
  const spans = (before) => {
    const all = [...document.querySelectorAll("[role=option],[role=radio],[role=menuitem],[role=menuitemradio],li,label,button")].filter(
      (e) => !before.has(e) && outside(e) && visible(e) && text(e).length < 40 && SPAN.test(text(e)),
    );
    return all.filter((e) => !all.some((o) => o !== e && e.contains(o)));
  };
  const settle = async (what, before) => {
    let chosen = false;
    for (let end = Date.now() + 1800; Date.now() < end; await wait(120)) {
      const fresh = (e) => !before.has(e);
      const list = standing === "Muted" && !undo && !chosen ? spans(before) : [];
      if (list.length > 1) {
        const pick = list.find((e) => text(e) === length);
        if (!pick) {
          const lengths = list.map(text);
          escape();
          return { choose: lengths };
        }
        press(pick);
        chosen = true;
        end = Date.now() + 1800;
        await wait(200);
      }
      const sure = [...document.querySelectorAll("[role=dialog] button,[role=alertdialog] button,[class*=modal i] button,button")]
        .filter((e) => visible(e) && fresh(e) && !e.disabled)
        .find((e) => names(e).some((n) => what.test(n) || CONFIRM.test(n)));
      if (sure) {
        press(sure);
        before.add(sure);
        end = Date.now() + 1800;
      }
      const said = [...document.querySelectorAll("*")].find(
        (e) => fresh(e) && outside(e) && !e.children.length && !e.closest("button,[role=button]") && text(e).length < 120 && words.done.test(text(e)) && visible(e),
      );
      if (said && !undo) return { sure: true };
    }
    return { sure: false };
  };

  // Kartu profil dari komentar penonton. Nama tampilan bisa kembar, jadi nama akunnya harus cocok.
  const authors = () =>
    [...document.querySelectorAll("a,button,span,div,p,strong")].filter(
      (e) =>
        visible(e) &&
        !e.closest("[role=dialog]") &&
        (/\/@([\w.]+)\/?$/.exec(e.getAttribute("href") || "")?.[1]?.toLowerCase() === account || [name, handle, `@${handle}`].includes(text(e))) &&
        ![...e.children].some((c) => text(c) === text(e)),
    );
  const card = async (what) => {
    let doubt = false;
    for (const author of authors().slice(-4).reverse()) {
      const before = scan();
      feed = scroller(author) || author.closest("[class*=chat i]");
      const row = author.closest("[data-e2e*=message],[class*=message i],li") || author;
      const link = author.closest("a[href]") || row.querySelector("a[href*='/@']");
      // Tautan sesudah nama bisa berupa sebutan orang lain di dalam komentarnya.
      const leads = link && (link.contains(author) || link.compareDocumentPosition(author) & Node.DOCUMENT_POSITION_FOLLOWING);
      const own = !!leads && accountOf(link) === account;
      press(author);
      // Nama akunnya dicari di dalam kartu itu sendiri, bukan di komentar yang kebetulan baru masuk.
      const mine = (e) => {
        while (e.parentElement && !e.parentElement.contains(author)) e = e.parentElement;
        return [e, ...e.querySelectorAll("*")].some((x) => !x.children.length && (accountOf(x) === account || text(x).toLowerCase() === account));
      };
      const fresh = (e) => !before.has(e);
      const opened = await until(() => labelled(what).find(fresh) || labelled(MORE).find(fresh), 1800);
      if (opened && (own || (await until(() => mine(opened), 700)))) {
        let hit = labelled(what).find(fresh);
        if (!hit) {
          press(button(opened));
          hit = await until(() => labelled(what).find(fresh), 1800);
        }
        return { hit, before };
      }
      doubt ||= !!opened;
      escape();
      await wait(150);
    }
    return { doubt, absent: !doubt };
  };

  window.addEventListener("click", stay, true);
  try {
    if (task === "list") {
      const hit = await section(words.list);
      if (!hit) return { missing: true };
      press(button(hit));
      const people = await walk();
      escape();
      return { people };
    }
    if (task === "lengths") {
      const hit = await section(LENGTH);
      if (!hit) return { choose: [] };
      const before = scan();
      press(button(hit));
      const list = (await until(() => spans(before).length > 1 && spans(before), 1500)) || [];
      const pick = list.find((e) => text(e) === length);
      const choose = list.map(text);
      if (pick) press(pick);
      escape();
      await wait(150);
      return { choose, set: !!pick };
    }
    if (task === "undo") {
      const hit = await section(words.list);
      if (!hit) return { missing: true };
      press(button(hit));
      const same = (r) => (r.handle && account ? r.handle === account : r.name === name && rows().filter((o) => o.name === name).length === 1);
      const row = await walk(same);
      if (!row) return { absent: true };
      const before = scan();
      press(button(row.b));
      await settle(words.undo, before);
      const gone = await until(() => !rows().some(same), 1500);
      escape();
      return { sure: !!gone };
    }
    if (task === "profile") {
      const here = () => location.pathname.toLowerCase().replace(/\/$/, "") === `/@${account}`;
      const [what, back] = undo ? [words.undo, words.add] : [words.add, words.undo];
      const more = await until(() => here() && (labelled(what)[0] || labelled(MORE)[0]), 8000);
      if (!more) return { missing: true };
      const before = scan();
      let hit = labelled(what)[0];
      if (!hit) {
        press(button(more));
        hit = await until(() => labelled(what)[0], 1500);
      }
      // Tombol kebalikannya sudah ada, jadi keadaannya memang sudah seperti yang diminta.
      if (!hit) return labelled(back)[0] ? { sure: true } : { missing: true };
      press(button(hit));
      const r = await settle(what, before);
      return r.sure ? r : { sure: !!(await until(() => labelled(back)[0] && !labelled(what)[0], 1500)) };
    }
    if (task === "card") {
      const found = await card(words.add);
      if (!found.hit) return { absent: !!found.absent, doubt: !!found.doubt, missing: !found.absent && !found.doubt };
      press(button(found.hit));
      const r = await settle(words.add, found.before);
      if (r.sure || r.choose) return r;
      // Tidak ada pemberitahuan, jadi menunya dibuka lagi: tombol kebalikannya hanya ada bila tindakannya berlaku.
      escape();
      await wait(200);
      const again = await card(words.undo);
      escape();
      return { sure: !!again.hit };
    }
    return {};
  } finally {
    window.removeEventListener("click", stay, true);
  }
}
