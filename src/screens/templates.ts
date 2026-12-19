import { invoke, errText } from "../api";
import { backdrop, captionFromTemplate, captionTextEl } from "../caption";
import { emptyState, h, icon } from "../dom";
import { currentClip, currentProject, emit, navigate, refreshTemplates, store, toast } from "../store";
import type { Template } from "../types";
import { TEMPLATE_CATEGORIES } from "../types";


const local = {
  category: "All",
  search: "",
  selectedId: "",
  showCustomForm: false,
  customName: "",
  showImport: false,
  importText: "",
};

function sampleText(): string {
  const clip = currentClip();
  const text = (clip?.title || clip?.edit.transcriptText || "Stop making this mistake").trim();
  return text.split(/\s+/).slice(0, 4).join(" ");
}

async function applyTemplate(t: Template): Promise<void> {
  const project = currentProject();
  const clip = currentClip();
  local.selectedId = t.id;
  if (!project || !clip) {
    toast("Template selected. Generate a clip first to apply it in the Editor.");
    emit();
    return;
  }
  clip.edit.caption = captionFromTemplate(t, clip.edit.caption);
  try {
    await invoke("update_clip_edit", { projectId: project.id, clipId: clip.id, edit: clip.edit });
    toast(`"${t.name}" applied to Clip #${clip.rank}.`);
  } catch (e) {
    toast(errText(e));
  }
  emit();
}

async function saveCustom(): Promise<void> {
  const clip = currentClip();
  const name = local.customName.trim();
  if (!name) {
    toast("Give your template a name first.");
    return;
  }
  if (!clip) {
    toast("Open a clip in the Editor first — the custom template copies its current style.");
    return;
  }
  const cap = clip.edit.caption;
  const base = store.templates.find((t) => t.id === cap.templateId);
  const template: Template = {
    id: `custom-${Date.now().toString(36)}`,
    name,
    category: "My templates",
    builtin: false,
    style: {
      font: cap.font,
      sizePx: cap.sizePx,
      primaryColor: base?.style.primaryColor ?? "#FFFFFF",
      highlightColor: cap.highlightColor,
      strokeColor: base?.style.strokeColor ?? "#000000",
      strokePx: cap.strokePx,
      background: cap.background,
      backgroundColor: base?.style.backgroundColor ?? "#000000",
      animation: cap.animation,
      uppercase: base?.style.uppercase ?? true,
      positionPreset: cap.y < 660 ? "top" : cap.y < 1260 ? "center" : "bottom",
    },
  };
  try {
    await invoke("save_custom_template", { template });
    await refreshTemplates();
    local.showCustomForm = false;
    local.customName = "";
    local.category = "My templates";
    toast(`Template "${name}" saved.`);
  } catch (e) {
    toast(errText(e));
  }
  emit();
}

async function exportJson(): Promise<void> {
  try {
    const json = await invoke<string>("export_templates_json");
    const blob = new Blob([json], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = h("a", { href: url, download: "avroclip-templates.json" });
    document.body.append(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
    toast("Custom templates exported as JSON.");
  } catch (e) {
    toast(errText(e));
  }
}

async function importJson(json: string): Promise<void> {
  if (!json.trim()) {
    toast("Paste template JSON or choose a file first.");
    return;
  }
  try {
    JSON.parse(json);
  } catch {
    toast("That is not valid JSON.");
    return;
  }
  try {
    await invoke("import_templates_json", { json });
    await refreshTemplates();
    local.showImport = false;
    local.importText = "";
    toast("Templates imported.");
  } catch (e) {
    toast(errText(e));
  }
  emit();
}

export function renderTemplates(): HTMLElement {
  const clip = currentClip();
  if (!local.selectedId && clip) local.selectedId = clip.edit.caption.templateId;

  const search = h("input", {
    class: "input",
    type: "search",
    placeholder: "Search templates…",
    value: local.search,
    "aria-label": "Search templates",
  }) as HTMLInputElement;
  search.addEventListener("input", () => {
    local.search = search.value;
    // Re-render grid only, keeping focus in the search box.
    const grid = document.getElementById("lib-grid");
    if (grid) grid.replaceWith(gridEl());
    const count = document.getElementById("lib-count");
    if (count) count.textContent = countText();
  });

  const customBtn = h("button", { class: "btn primary", type: "button", style: "min-height:40px" },
    icon("plus", 14), "Custom template");
  customBtn.addEventListener("click", () => {
    local.showCustomForm = !local.showCustomForm;
    emit();
  });

  const wrap = h(
    "div",
    { class: "content lib" },
    h(
      "div",
      { class: "lib-head" },
      h(
        "div",
        {},
        h("h2", {}, "Subtitle template library"),
        h("p", { id: "lib-count" }, countText()),
      ),
      h("div", { class: "lib-search" }, icon("search"), search),
      customBtn,
    ),
    categoryRow(),
  );

  if (local.showCustomForm) wrap.append(customForm());
  if (local.showImport) wrap.append(importForm());
  wrap.append(gridEl());

  const selected = store.templates.find((t) => t.id === local.selectedId);
  const importBtn = h("button", { class: "btn", type: "button" }, "Import JSON");
  importBtn.addEventListener("click", () => {
    local.showImport = !local.showImport;
    emit();
  });
  const exportBtn = h("button", { class: "btn", type: "button" }, icon("download", 14), "Export JSON");
  exportBtn.addEventListener("click", () => void exportJson());
  const useBtn = h("button", { class: "btn primary", type: "button", style: "min-height:40px;padding:0 18px" },
    "Use in Editor");
  useBtn.disabled = !selected;
  useBtn.addEventListener("click", async () => {
    if (selected) await applyTemplate(selected);
    navigate("editor");
  });

  wrap.append(
    h(
      "div",
      { class: "lib-foot" },
      h("b", {}, selected ? `${selected.name} selected` : "No template selected"),
      h("span", {}, clip
        ? `Applies to Clip #${clip.rank}. Position, size and colour can be changed in the Editor, then saved as your own template.`
        : "Generate a clip to apply a template."),
      h("span", { class: "spacer" }),
      importBtn,
      exportBtn,
      useBtn,
    ),
  );
  return wrap;
}

function countText(): string {
  const n = store.templates.length;
  return n === 0
    ? "Templates load from the local engine."
    : `${n} templates · word-by-word highlight on all · save your own custom styles`;
}

function categoryRow(): HTMLElement {
  const row = h("div", { class: "catrow", style: "margin:0" });
  for (const c of TEMPLATE_CATEGORIES) {
    const count =
      c === "All" ? store.templates.length
      : c === "My templates" ? store.templates.filter((t) => !t.builtin).length
      : store.templates.filter((t) => t.category === c).length;
    const b = h("button", { type: "button", class: local.category === c ? "on" : "" },
      count > 0 ? `${c} ${count}` : c);
    b.addEventListener("click", () => {
      local.category = c;
      emit();
    });
    row.append(b);
  }
  return row;
}

function filtered(): Template[] {
  const q = local.search.trim().toLowerCase();
  return store.templates.filter((t) => {
    if (local.category === "My templates" && t.builtin) return false;
    if (local.category !== "All" && local.category !== "My templates" && t.category !== local.category)
      return false;
    if (q && !`${t.name} ${t.category}`.toLowerCase().includes(q)) return false;
    return true;
  });
}

function gridEl(): HTMLElement {
  const list = filtered();
  if (store.templates.length === 0) {
    return h(
      "div",
      { id: "lib-grid", class: "panel", style: "display:flex;min-height:300px" },
      emptyState(
        "No templates loaded",
        "The template library comes from the local engine. Open AvroClip Studio on your PC and templates will appear here.",
      ),
    );
  }
  if (list.length === 0) {
    return h(
      "div",
      { id: "lib-grid", class: "panel", style: "display:flex;min-height:220px" },
      emptyState("Nothing matches", "Try another category or clear the search."),
    );
  }
  const grid = h("div", { id: "lib-grid", class: "lib-grid" });
  for (const t of list) {
    const phone = h("span", { class: "phone" });
    phone.style.background = backdrop(t.id);
    phone.append(
      captionTextEl(sampleText(), {
        font: t.style.font,
        fontSizePx: 17,
        highlightColor: t.style.highlightColor,
        primaryColor: t.style.primaryColor,
        strokePx: Math.min(t.style.strokePx, 6),
        uppercase: t.style.uppercase,
        background: t.style.background,
        backgroundColor: t.style.backgroundColor,
      }),
    );
    const card = h(
      "div",
      { class: `lib-card${local.selectedId === t.id ? " on" : ""}`, role: "button", tabindex: "0" },
      phone,
      h("b", {}, t.name),
      h("small", {}, `${t.category} · ${t.style.font}${t.builtin ? "" : " · Custom"}`),
    );
    card.addEventListener("click", () => void applyTemplate(t));
    card.addEventListener("keydown", (e) => {
      if (e.key === "Enter") void applyTemplate(t);
    });
    if (!t.builtin) {
      const del = h("button", { class: "btn small danger", type: "button" }, icon("trash", 13), "Delete");
      del.addEventListener("click", async (e) => {
        e.stopPropagation();
        try {
          await invoke("delete_custom_template", { id: t.id });
          await refreshTemplates();
          toast(`Template "${t.name}" deleted.`);
        } catch (err) {
          toast(errText(err));
        }
        emit();
      });
      card.append(h("div", { class: "card-actions" }, del));
    }
    grid.append(card);
  }
  return grid;
}

function customForm(): HTMLElement {
  const name = h("input", {
    class: "input",
    type: "text",
    placeholder: "Template name — e.g. Amar Style",
    value: local.customName,
    "aria-label": "Custom template name",
  }) as HTMLInputElement;
  name.addEventListener("input", () => (local.customName = name.value));
  name.addEventListener("keydown", (e) => {
    if (e.key === "Enter") void saveCustom();
  });
  const save = h("button", { class: "btn primary", type: "button" }, "Save from current clip style");
  save.addEventListener("click", () => void saveCustom());
  return h(
    "div",
    { class: "panel", style: "padding:14px 16px" },
    h("div", { class: "inline-form" }, name, save),
    h("p", { class: "hint", style: "margin-top:8px" },
      "Copies font, size, stroke, highlight colour, background, animation and position from the current clip."),
  );
}

function importForm(): HTMLElement {
  const area = h("textarea", {
    class: "input",
    rows: "5",
    placeholder: "Paste exported template JSON here…",
    "aria-label": "Template JSON",
  }) as HTMLTextAreaElement;
  area.value = local.importText;
  area.addEventListener("input", () => (local.importText = area.value));
  const file = h("input", { type: "file", accept: ".json,application/json", style: "display:none" }) as HTMLInputElement;
  file.addEventListener("change", async () => {
    const f = file.files?.[0];
    if (f) await importJson(await f.text());
  });
  const pick = h("button", { class: "btn", type: "button" }, icon("file", 14), "Choose JSON file");
  pick.addEventListener("click", () => file.click());
  const doImport = h("button", { class: "btn primary", type: "button" }, "Import");
  doImport.addEventListener("click", () => void importJson(area.value));
  return h(
    "div",
    { class: "panel", style: "padding:14px 16px;display:flex;flex-direction:column;gap:10px" },
    area,
    h("div", { class: "inline-form" }, pick, doImport, file),
  );
}
