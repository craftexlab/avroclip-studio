import { invoke, errText, fileUrl } from "../api";
import { backdrop } from "../caption";
import {
  emptyState,
  field,
  fmtDateTime,
  h,
  icon,
  pill,
  seg,
  selectEl,
  statusPill,
} from "../dom";
import { currentProject, emit, navigate, refreshApp, store, toast } from "../store";
import type { Clip, Playlist, PreparedPublish, Project, PublishItemInput } from "../types";

interface Draft {
  title: string;
  description: string;
  tagsText: string;
  hashtags: string[];
  privacy: string;
  playlistId: string;
  categoryId: string;
  madeForKids: boolean;
  scheduleLocal: string; // datetime-local value, "" = upload now
  thumbnailPath: string | null;
  thumbnails: string[];
  prepared: boolean;
  include: boolean;
}

const CATEGORIES: [string, string][] = [
  ["22", "People & Blogs"],
  ["27", "Education"],
  ["24", "Entertainment"],
  ["28", "Science & Technology"],
  ["25", "News & Politics"],
  ["17", "Sports"],
  ["20", "Gaming"],
  ["23", "Comedy"],
  ["10", "Music"],
];

const local = {
  drafts: new Map<string, Draft>(),
  activeClipId: "",
  playlists: null as Playlist[] | null,
  perDay: 2,
  times: ["09:00", "20:00", "13:00"],
  startDate: "",
  busy: "",
};

function draftFor(clip: Clip): Draft {
  let d = local.drafts.get(clip.id);
  if (!d) {
    d = {
      title: clip.title,
      description: "",
      tagsText: "",
      hashtags: [],
      privacy: "public",
      playlistId: "",
      categoryId: "22",
      madeForKids: false,
      scheduleLocal: "",
      thumbnailPath: null,
      thumbnails: [],
      prepared: false,
      include: true,
    };
    local.drafts.set(clip.id, d);
  }
  return d;
}

async function ensurePlaylists(): Promise<void> {
  if (local.playlists !== null) return;
  try {
    local.playlists = await invoke<Playlist[]>("list_playlists");
  } catch {
    local.playlists = [];
  }
  emit();
}

async function prepare(project: Project, clip: Clip): Promise<void> {
  const d = draftFor(clip);
  try {
    local.busy = "prepare";
    emit();
    const p = await invoke<PreparedPublish>("prepare_publish", {
      projectId: project.id,
      clipId: clip.id,
    });
    d.title = p.title || d.title;
    d.description = p.description;
    d.tagsText = p.tags.join(", ");
    d.hashtags = p.hashtags;
    d.thumbnails = p.thumbnails ?? [];
    d.prepared = true;
    toast("Title, description and tags auto-filled — edit anything before uploading.");
  } catch (e) {
    toast(errText(e));
  } finally {
    local.busy = "";
    emit();
  }
}

async function genThumbs(project: Project, clip: Clip): Promise<void> {
  const d = draftFor(clip);
  try {
    local.busy = "thumbs";
    emit();
    d.thumbnails = await invoke<string[]>("generate_thumbnails", {
      projectId: project.id,
      clipId: clip.id,
      title: d.title,
    });
    if (d.thumbnails.length === 0) {
      toast("No thumbnails generated yet — export the clip first, then try again.");
    }
  } catch (e) {
    toast(errText(e));
  } finally {
    local.busy = "";
    emit();
  }
}

function channelCard(): HTMLElement {
  const channel = store.app?.channel;
  const card = h("section", { class: "panel chan-card" });
  if (channel?.connected) {
    const disconnect = h("button", { class: "btn small danger", type: "button" }, "Disconnect");
    disconnect.addEventListener("click", async () => {
      try {
        await invoke("disconnect_youtube");
        local.playlists = null;
        await refreshApp();
        toast("YouTube channel disconnected.");
      } catch (e) {
        toast(errText(e));
      }
    });
    card.append(
      h("span", { class: "avatar" }, (channel.name || "Y").charAt(0).toUpperCase()),
      h(
        "div",
        {},
        h("b", { style: "font-size:13.5px" }, channel.name),
        h("div", { class: "clip-sub" }, `${channel.handle} · YouTube connected`),
      ),
      h("span", { class: "spacer" }),
      pill("Connected", "green"),
      disconnect,
    );
    return card;
  }

  const file = h("input", {
    type: "file", accept: ".json,application/json", style: "display:none",
  }) as HTMLInputElement;
  file.addEventListener("change", async () => {
    const f = file.files?.[0];
    if (!f) return;
    try {
      await invoke("import_client_secret", { json: await f.text() });
      toast("Client secret imported. Now connect your channel.");
    } catch (e) {
      toast(errText(e));
    }
    emit();
  });
  const importBtn = h("button", { class: "btn", type: "button" }, icon("file", 14), "Import client_secret.json");
  importBtn.addEventListener("click", () => file.click());
  const connect = h("button", { class: "btn green", type: "button" }, "Connect YouTube");
  connect.addEventListener("click", async () => {
    try {
      local.busy = "connect";
      emit();
      await invoke("connect_youtube");
      local.playlists = null;
      await refreshApp();
      toast("YouTube channel connected.");
    } catch (e) {
      toast(errText(e));
    } finally {
      local.busy = "";
      emit();
    }
  });
  const guide = h("button", { class: "btn small", type: "button" }, "Setup guide");
  guide.addEventListener("click", () => navigate("settings"));
  card.append(
    h("span", { class: "avatar off" }, "Y"),
    h(
      "div",
      {},
      h("b", { style: "font-size:13.5px" }, "YouTube not connected"),
      h("div", { class: "clip-sub" },
        "Import your Google OAuth client_secret.json, then connect. Uploads use your own quota."),
    ),
    h("span", { class: "spacer" }),
    guide,
    importBtn,
    connect,
    file,
  );
  return card;
}

function batchBar(clips: Clip[]): HTMLElement {
  if (!local.startDate) {
    const tomorrow = new Date(Date.now() + 86400000);
    local.startDate = tomorrow.toISOString().slice(0, 10);
  }
  const dateInput = h("input", {
    class: "input", type: "date", value: local.startDate, "aria-label": "Batch start date",
  }) as HTMLInputElement;
  dateInput.style.width = "auto";
  dateInput.addEventListener("change", () => (local.startDate = dateInput.value));

  const timesWrap = h("span", { class: "times" });
  for (let i = 0; i < local.perDay; i++) {
    const t = h("input", {
      class: "input", type: "time", value: local.times[i], "aria-label": `Publish time ${i + 1}`,
    }) as HTMLInputElement;
    t.addEventListener("change", () => (local.times[i] = t.value || "09:00"));
    timesWrap.append(t);
  }

  const apply = h("button", { class: "btn small primary", type: "button" },
    `Apply to ${clips.filter((c) => draftFor(c).include).length} clips`);
  apply.addEventListener("click", () => {
    const included = clips.filter((c) => draftFor(c).include);
    included.forEach((clip, i) => {
      const day = new Date(`${local.startDate}T${local.times[i % local.perDay]}:00`);
      day.setDate(day.getDate() + Math.floor(i / local.perDay));
      const pad = (n: number) => String(n).padStart(2, "0");
      draftFor(clip).scheduleLocal =
        `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}T${pad(day.getHours())}:${pad(day.getMinutes())}`;
    });
    toast(`Batch schedule applied — ${local.perDay} per day from ${local.startDate}.`);
    emit();
  });

  return h(
    "div",
    { class: "batch" },
    h("b", {}, "Batch schedule"),
    seg<number>(
      [
        { value: 1, label: "1 / day" },
        { value: 2, label: "2 / day" },
        { value: 3, label: "3 / day" },
      ],
      local.perDay,
      (v) => {
        local.perDay = v;
        emit();
      },
    ),
    timesWrap,
    dateInput,
    h("span", { class: "spacer" }),
    apply,
  );
}

function clipsPanel(project: Project, clips: Clip[]): HTMLElement {
  const tbody = h("tbody");
  for (const clip of clips) {
    const d = draftFor(clip);
    const cb = h("input", { class: "cb", type: "checkbox", "aria-label": `Include clip ${clip.rank}` }) as HTMLInputElement;
    cb.checked = d.include;
    cb.addEventListener("click", (e) => e.stopPropagation());
    cb.addEventListener("change", () => {
      d.include = cb.checked;
      emit();
    });
    const thumb = h("div", { class: "thumb" });
    thumb.style.background = backdrop(clip.id);
    const words = d.title.split(/\s+/);
    thumb.append(h("i", {}, words.slice(0, 3).join(" ").toUpperCase()), h("u", {}, words.slice(3, 6).join(" ")));
    const row = h(
      "tr",
      { class: clip.id === local.activeClipId ? "sel" : "" },
      h("td", { style: "width:36px" }, cb),
      h("td", { style: "width:54px" }, thumb),
      h(
        "td",
        {},
        h("div", { class: "clip-title" }, d.title || clip.title),
        h("div", { class: "clip-sub" },
          d.scheduleLocal ? `Scheduled ${fmtDateTime(new Date(d.scheduleLocal).toISOString())}` : "Upload now"),
      ),
      h("td", { style: "width:110px" }, d.privacy.charAt(0).toUpperCase() + d.privacy.slice(1)),
      h("td", { style: "width:120px" }, statusPill(clip.status)),
    );
    row.addEventListener("click", () => {
      local.activeClipId = clip.id;
      store.currentClipId = clip.id;
      emit();
    });
    tbody.append(row);
  }

  const queueBtn = h("button", { class: "btn green big", type: "button" },
    icon("upload", 15),
    `Queue ${clips.filter((c) => draftFor(c).include).length} upload${clips.filter((c) => draftFor(c).include).length === 1 ? "" : "s"}`);
  queueBtn.addEventListener("click", () => void queueUploads(project, clips));

  return h(
    "section",
    { class: "panel pub-left" },
    batchBar(clips),
    h(
      "div",
      { class: "table-wrap" },
      h(
        "table",
        {},
        h("thead", {}, h("tr", {},
          h("th", { style: "width:36px" }), h("th", { style: "width:54px" }),
          h("th", {}, "Selected clip"), h("th", { style: "width:110px" }, "Privacy"),
          h("th", { style: "width:120px" }, "Status"))),
        tbody,
      ),
    ),
    h("div", { class: "export-row" },
      h("span", { class: "hint" }, "Scheduled uploads are set on YouTube — your PC can stay off."),
      h("span", { class: "spacer" }),
      queueBtn),
  );
}

async function queueUploads(project: Project, clips: Clip[]): Promise<void> {
  if (!store.app?.channel?.connected) {
    toast("Connect your YouTube channel first.");
    return;
  }
  const included = clips.filter((c) => draftFor(c).include);
  if (included.length === 0) {
    toast("Tick at least one clip to queue.");
    return;
  }
  const items: PublishItemInput[] = included.map((clip) => {
    const d = draftFor(clip);
    return {
      projectId: project.id,
      clipId: clip.id,
      title: d.title.trim() || clip.title,
      description: d.description,
      tags: d.tagsText.split(",").map((t) => t.trim()).filter(Boolean),
      privacy: d.privacy,
      playlistId: d.playlistId || null,
      categoryId: d.categoryId,
      madeForKids: d.madeForKids,
      scheduleAt: d.scheduleLocal ? new Date(d.scheduleLocal).toISOString() : null,
      thumbnailPath: d.thumbnailPath,
    };
  });
  try {
    local.busy = "queue";
    emit();
    await invoke("queue_publish", { items });
    toast(`${items.length} upload${items.length > 1 ? "s" : ""} queued.`);
    await refreshApp();
  } catch (e) {
    toast(errText(e));
  } finally {
    local.busy = "";
    emit();
  }
}

function queuePanel(): HTMLElement {
  const queue = store.app?.queue ?? [];
  const head = h("div", { class: "panel-head" },
    h("b", {}, "Upload queue"),
    h("span", {}, queue.length ? `${queue.length} items` : "Empty"));
  if (queue.length === 0) {
    return h("section", { class: "panel" }, head,
      h("p", { class: "hint", style: "padding:16px" },
        "Nothing queued yet. Select clips above and queue uploads — progress and retries will show here."));
  }
  const tbody = h("tbody");
  for (const item of queue) {
    const bar = h("div", { class: "bar", style: "margin-top:7px;width:220px" }, h("i"));
    (bar.firstChild as HTMLElement).style.width = `${Math.min(100, item.percent)}%`;
    bar.dataset.queueBar = item.id;
    const statusCell = h("td", { style: "width:170px" });
    statusCell.dataset.queueStatus = item.id;
    statusCell.append(statusPill(item.status === "uploading" ? `Uploading ${Math.round(item.percent)}%` : item.status));

    const actions = h("td", { style: "width:170px" });
    const s = item.status.toLowerCase();
    if (s.includes("fail") || s.includes("error") || s.includes("cancel")) {
      const retry = h("button", { class: "btn small", type: "button" }, icon("refresh", 13), "Retry");
      retry.addEventListener("click", async () => {
        try {
          await invoke("retry_queue_item", { id: item.id });
          await refreshApp();
        } catch (e) {
          toast(errText(e));
        }
      });
      actions.append(retry);
    }
    if (["queued", "scheduled", "uploading", "pending"].some((k) => s.includes(k))) {
      const cancel = h("button", { class: "btn small danger", type: "button" }, "Cancel");
      cancel.addEventListener("click", async () => {
        try {
          await invoke("cancel_queue_item", { id: item.id });
          await refreshApp();
        } catch (e) {
          toast(errText(e));
        }
      });
      actions.append(cancel);
    }

    tbody.append(
      h("tr", {},
        h("td", {},
          h("div", { class: "clip-title" }, item.title),
          h("div", { class: "clip-sub" },
            item.error
              ? item.error
              : item.videoId
                ? `youtube.com/watch?v=${item.videoId}`
                : item.scheduleAt
                  ? `Scheduled ${fmtDateTime(item.scheduleAt)}`
                  : item.status),
          item.percent > 0 && item.percent < 100 ? bar : null),
        h("td", { class: "mono", style: "width:150px" }, fmtDateTime(item.scheduleAt)),
        h("td", { style: "width:100px" }, item.privacy),
        statusCell,
        actions),
    );
  }
  return h(
    "section",
    { class: "panel", style: "overflow:hidden" },
    head,
    h("div", { class: "table-wrap", style: "max-height:340px" },
      h("table", {},
        h("thead", {}, h("tr", {},
          h("th", {}, "Clip"), h("th", { style: "width:150px" }, "Publish time"),
          h("th", { style: "width:100px" }, "Privacy"), h("th", { style: "width:170px" }, "Status"),
          h("th", { style: "width:170px" }, ""))),
        tbody)),
  );
}

function metadataPanel(project: Project, clip: Clip): HTMLElement {
  const d = draftFor(clip);
  void ensurePlaylists();

  const title = h("input", { class: "input", type: "text", maxlength: "100", value: d.title }) as HTMLInputElement;
  const titleCount = h("div", { class: "char-count" }, `${d.title.length} / 100`);
  title.addEventListener("input", () => {
    d.title = title.value;
    titleCount.textContent = `${title.value.length} / 100`;
  });

  const desc = h("textarea", { class: "input", rows: "4" }) as HTMLTextAreaElement;
  desc.value = d.description;
  desc.addEventListener("input", () => (d.description = desc.value));

  const tags = h("input", {
    class: "input", type: "text", value: d.tagsText, placeholder: "bangla tips, shorts, podcast",
  }) as HTMLInputElement;
  tags.addEventListener("input", () => (d.tagsText = tags.value));

  const autoFill = h("button", { class: "btn small", type: "button" },
    local.busy === "prepare" ? "Generating…" : "Auto-fill from clip");
  autoFill.disabled = local.busy === "prepare";
  autoFill.addEventListener("click", () => void prepare(project, clip));

  const thumbSection: HTMLElement[] = [
    h("div", { style: "display:flex;align-items:center;gap:10px" },
      h("span", { class: "label" }, "Thumbnail"),
      h("span", { class: "spacer", style: "flex:1" }),
      (() => {
        const b = h("button", { class: "btn small", type: "button" },
          local.busy === "thumbs" ? "Generating…" : "Generate options");
        b.disabled = local.busy === "thumbs";
        b.addEventListener("click", () => void genThumbs(project, clip));
        return b;
      })()),
  ];
  if (d.thumbnails.length === 0) {
    thumbSection.push(h("p", { class: "hint" },
      "No thumbnail options yet. Export the clip, then generate options from its frames."));
  } else {
    const opts = h("div", { class: "thumb-opts" });
    d.thumbnails.forEach((path, i) => {
      const btn = h("button", { type: "button", class: d.thumbnailPath === path ? "on" : "" },
        h("img", { src: fileUrl(path), alt: `Thumbnail option ${i + 1}` }),
        `Option ${i + 1}`);
      btn.addEventListener("click", () => {
        d.thumbnailPath = path;
        emit();
      });
      opts.append(btn);
    });
    thumbSection.push(opts);
  }

  const privacy = selectEl(
    [
      { value: "public", label: "Public" },
      { value: "unlisted", label: "Unlisted" },
      { value: "private", label: "Private" },
    ],
    d.privacy,
    (v) => { d.privacy = v; emit(); },
  );
  const playlist = selectEl(
    [
      { value: "", label: local.playlists === null ? "Loading playlists…" : "No playlist" },
      ...(local.playlists ?? []).map((p) => ({ value: p.id, label: p.title })),
    ],
    d.playlistId,
    (v) => (d.playlistId = v),
  );
  const category = selectEl(
    CATEGORIES.map(([id, name]) => ({ value: id, label: name })),
    d.categoryId,
    (v) => (d.categoryId = v),
  );
  const kids = h("button", {
    type: "button", class: `toggle${d.madeForKids ? "" : " off"}`,
    role: "switch", "aria-checked": String(d.madeForKids), "aria-label": "Made for kids",
  });
  kids.addEventListener("click", () => {
    d.madeForKids = !d.madeForKids;
    emit();
  });

  const schedule = h("input", {
    class: "input", type: "datetime-local", value: d.scheduleLocal, "aria-label": "Schedule date and time",
  }) as HTMLInputElement;
  schedule.addEventListener("change", () => {
    d.scheduleLocal = schedule.value;
    emit();
  });
  const modeSeg = seg<string>(
    [
      { value: "now", label: "Upload now" },
      { value: "schedule", label: "Schedule" },
    ],
    d.scheduleLocal ? "schedule" : "now",
    (v) => {
      if (v === "now") d.scheduleLocal = "";
      else if (!d.scheduleLocal) {
        const t = new Date(Date.now() + 3600000);
        const pad = (n: number) => String(n).padStart(2, "0");
        d.scheduleLocal = `${t.getFullYear()}-${pad(t.getMonth() + 1)}-${pad(t.getDate())}T${pad(t.getHours())}:${pad(t.getMinutes())}`;
      }
      emit();
    },
  );

  const quota = store.app?.quotaUsedToday ?? 0;
  const quotaBar = h("div", { class: "bar" }, h("i"));
  (quotaBar.firstChild as HTMLElement).style.width = `${Math.min(100, quota)}%`;

  return h(
    "aside",
    { class: "panel pub-right" },
    h("h3", {}, "Publish settings"),
    h("div", { class: "sub" }, `Clip #${clip.rank} · ${d.prepared ? "auto-generated, fully editable" : "not auto-filled yet"}`),
    autoFill,
    field("Title", h("div", {}, title, titleCount)),
    field("Description", desc),
    d.hashtags.length
      ? h("div", { class: "tagrow" }, ...d.hashtags.map((t) => h("span", {}, t)))
      : null,
    field("Tags (comma separated)", tags),
    ...thumbSection,
    h("div", { class: "grid2" }, field("Privacy", privacy), field("Playlist", playlist)),
    h("div", { class: "grid2" },
      field("Category", category),
      h("div", { class: "field-wrap" },
        h("span", { class: "label" }, "Made for kids"),
        h("div", { style: "display:flex;align-items:center;gap:10px;min-height:34px" },
          kids, h("span", { class: "hint" }, d.madeForKids ? "Yes" : "No")))),
    field("When", modeSeg),
    d.scheduleLocal ? field("Schedule time", schedule) : null,
    h("div", { class: "quota" },
      h("div", { class: "quota-row" },
        h("span", {}, "Today's upload quota"),
        h("b", {}, `${quota} / 100`)),
      quotaBar,
      h("p", { class: "hint", style: "margin-top:8px" },
        "Your own Google API project quota — roughly 100 uploads a day at the default limit.")),
  );
}

export function renderPublish(): HTMLElement {
  const project = currentProject();
  const selected = project?.clips.filter((c) => c.selected) ?? [];
  if (selected.length && !selected.some((c) => c.id === local.activeClipId)) {
    local.activeClipId = selected[0].id;
  }
  const active = selected.find((c) => c.id === local.activeClipId) ?? null;

  const left = h("div", { class: "pub-col" }, channelCard());
  if (!project || selected.length === 0) {
    const go = h("button", { class: "btn primary", type: "button" }, "Go to Clips");
    go.addEventListener("click", () => navigate("clips"));
    left.append(
      h("section", { class: "panel", style: "display:flex;min-height:280px" },
        emptyState(
          "No clips selected",
          "Tick clips in the Clips screen (or use Select top N), then come back here to set titles, thumbnails and schedule.",
          go,
        )),
    );
  } else {
    left.append(clipsPanel(project, selected));
  }
  left.append(queuePanel());

  const wrap = h("div", { class: "content pub" }, left);
  if (project && active) wrap.append(metadataPanel(project, active));
  return wrap;
}
