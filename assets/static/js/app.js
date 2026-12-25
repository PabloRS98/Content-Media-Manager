(function () {
    "use strict";

    // ---------- Persistencia de grupos desplegables del sidebar ----------
    document.querySelectorAll("details[data-nav-group]").forEach(function (det) {
        var key = "mc_nav_" + det.getAttribute("data-nav-group");
        try {
            var v = localStorage.getItem(key);
            if (v === "0") det.removeAttribute("open");
            if (v === "1") det.setAttribute("open", "");
        } catch (e) {}
        det.addEventListener("toggle", function () {
            try { localStorage.setItem(key, det.open ? "1" : "0"); } catch (e) {}
        });
    });

    // ---------- Selector de tema (5 temas) ----------
    document.querySelectorAll("[data-set-theme]").forEach(function (btn) {
        btn.addEventListener("click", function () {
            var t = btn.getAttribute("data-set-theme");
            document.documentElement.setAttribute("data-theme", t);
            try { localStorage.setItem("mc_theme", t); } catch (e) {}
            fetch("/ajustes/tema", {
                method: "POST",
                headers: { "Content-Type": "application/x-www-form-urlencoded" },
                body: "tema=" + encodeURIComponent(t)
            }).catch(function () {});
            closeAllPopovers();
        });
    });

    // Vista previa en vivo y sincronización de localStorage para select[name="tema"]
    document.querySelectorAll('select[name="tema"]').forEach(function (sel) {
        sel.addEventListener("change", function () {
            var t = sel.value;
            document.documentElement.setAttribute("data-theme", t);
            try { localStorage.setItem("mc_theme", t); } catch (e) {}
        });
    });

    // Botón "Activar todos" para el selector de medios visibles
    document.querySelectorAll("[data-select-all-media]").forEach(function (btn) {
        btn.addEventListener("click", function () {
            document.querySelectorAll('.mc-media-toggle input[type="checkbox"]').forEach(function (cb) {
                cb.checked = true;
            });
        });
    });

    // Vista previa en vivo del selector de color por categoría
    document.querySelectorAll("[data-color-tipo]").forEach(function (inp) {
        inp.addEventListener("input", function () {
            var tipo = inp.getAttribute("data-color-tipo");
            if (tipo && /^#[0-9a-fA-F]{6}$/.test(inp.value)) {
                document.documentElement.style.setProperty("--c-" + tipo, inp.value);
            }
        });
    });

    // ---------- Popovers accesibles (uno abierto a la vez) ----------
    function closeAllPopovers() {
        document.querySelectorAll(".mc-popover-menu").forEach(function (m) {
            m.hidden = true;
        });
        document.querySelectorAll("[data-popover-trigger]").forEach(function (t) {
            t.setAttribute("aria-expanded", "false");
        });
    }

    document.addEventListener("click", function (ev) {
        var trigger = ev.target.closest("[data-popover-trigger]");
        if (trigger) {
            ev.preventDefault();
            ev.stopPropagation();
            var pop = trigger.closest(".mc-popover");
            var menu = pop ? pop.querySelector(".mc-popover-menu") : null;
            if (!menu) return;
            var wasHidden = menu.hidden;
            closeAllPopovers();
            menu.hidden = !wasHidden;
            trigger.setAttribute("aria-expanded", wasHidden ? "true" : "false");
            return;
        }
        if (!ev.target.closest(".mc-popover-menu")) {
            closeAllPopovers();
        }
    });

    // ---------- Diálogos (<dialog>): paleta, más móvil, editar, atajos ----------
    function openDialog(id) {
        var d = document.getElementById(id);
        if (d && typeof d.showModal === "function") {
            d.showModal();
            var input = d.querySelector("input[data-autofocus]");
            if (input) setTimeout(function () { input.focus(); }, 20);
        }
    }
    function closeDialog(d) {
        if (d && typeof d.close === "function") d.close();
    }

    document.addEventListener("click", function (ev) {
        var opener = ev.target.closest("[data-open-dialog]");
        if (opener) {
            ev.preventDefault();
            openDialog(opener.getAttribute("data-open-dialog"));
            return;
        }
        var closer = ev.target.closest("[data-close-dialog]");
        if (closer) {
            ev.preventDefault();
            closeDialog(closer.closest("dialog"));
            return;
        }
        if (ev.target.tagName === "DIALOG") {
            closeDialog(ev.target);
        }
    });

    // ---------- Atajos de teclado: Ctrl+K / / / ? / Escape ----------
    document.addEventListener("keydown", function (ev) {
        if (ev.key === "Escape") {
            closeAllPopovers();
            return;
        }
        var tag = (ev.target && ev.target.tagName) || "";
        var typing = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || (ev.target && ev.target.isContentEditable);
        if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "k") {
            ev.preventDefault();
            openDialog("mc-palette-dialog");
            return;
        }
        if (!typing && ev.key === "/") {
            ev.preventDefault();
            openDialog("mc-palette-dialog");
            return;
        }
        if (!typing && ev.key === "?") {
            ev.preventDefault();
            openDialog("mc-shortcuts-dialog");
        }
    });

    // ---------- Spoilers ----------
    document.addEventListener("click", function (ev) {
        var sp = ev.target.closest("[data-reveal-spoiler]");
        if (sp) {
            var target = sp.closest(".mc-spoiler-wrap") || sp.parentElement;
            if (target) {
                target.querySelectorAll(".mc-spoiler-blur").forEach(function (el) {
                    el.classList.add("revealed");
                });
            }
            if (sp.tagName === "BUTTON") sp.remove();
        }
    });

    // ---------- Toasts con Deshacer (5 s) ----------
    function showToast(detail) {
        var box = document.getElementById("mc-toasts");
        if (!box) return;
        var el = document.createElement("div");
        el.className = "mc-toast " + (detail.category || "ok");
        var span = document.createElement("span");
        span.textContent = detail.message || "";
        el.appendChild(span);

        if (detail.undoUrl) {
            var btn = document.createElement("button");
            btn.type = "button";
            btn.className = "mc-btn mc-btn-sm";
            btn.textContent = "Deshacer";
            btn.addEventListener("click", function () {
                fetch(detail.undoUrl, { method: "POST" }).then(function () {
                    window.location.reload();
                });
            });
            el.appendChild(btn);
        }
        box.appendChild(el);
        setTimeout(function () { el.remove(); }, detail.undoUrl ? 6000 : 4000);
    }

    document.body.addEventListener("showToast", function (ev) {
        if (ev.detail) showToast(ev.detail);
    });

    // ---------- Autodetectar clave API en Ajustes ----------
    var detectBtn = document.getElementById("mc-detect-key-btn");
    if (detectBtn) {
        detectBtn.addEventListener("click", function () {
            var inp = document.getElementById("mc-detect-key-input");
            var out = document.getElementById("mc-detect-key-out");
            if (!inp || !out) return;
            fetch("/ajustes/claves/detectar", {
                method: "POST",
                headers: { "Content-Type": "application/x-www-form-urlencoded" },
                body: "input=" + encodeURIComponent(inp.value)
            })
                .then(function (r) { return r.json(); })
                .then(function (d) {
                    out.textContent = d.provider ? "Detectado: " + d.provider : "No se reconoció el formato";
                })
                .catch(function () { out.textContent = "Error al detectar"; });
        });
    }

    // ---------- Botón "Probar clave" por proveedor en Ajustes ----------
    document.addEventListener("click", function (ev) {
        var btn = ev.target.closest("[data-test-provider]");
        if (!btn) return;
        var provider = btn.getAttribute("data-test-provider");
        var out = document.querySelector('[data-test-result="' + provider + '"]');
        var card = btn.closest(".mc-panel");
        var firstInput = card ? card.querySelector("input[type='password'], input[type='text']") : null;
        var val = firstInput ? firstInput.value.trim() : "";
        if (out) out.textContent = "Probando…";
        fetch("/ajustes/claves/probar", {
            method: "POST",
            headers: { "Content-Type": "application/x-www-form-urlencoded" },
            body: "provider=" + encodeURIComponent(provider) + "&value=" + encodeURIComponent(val)
        })
            .then(function (r) { return r.json(); })
            .then(function (d) {
                if (out) {
                    out.textContent = d.ok ? ("✓ " + (d.message || "OK")) : ("✕ " + (d.message || "Error"));
                    out.style.color = d.ok ? "var(--positive)" : "var(--negative)";
                }
            })
            .catch(function () {
                if (out) {
                    out.textContent = "✕ Error de red";
                    out.style.color = "var(--negative)";
                }
            });
    });
})();
