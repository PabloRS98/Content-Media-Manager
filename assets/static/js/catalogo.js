(function () {
    "use strict";

    var toggleBtn = document.getElementById("mc-bulk-toggle");
    var bar = document.getElementById("mc-bulk-bar");
    var countEl = document.getElementById("mc-bulk-count");
    var idsInput = document.getElementById("mc-bulk-ids");

    function updateBulk() {
        var checked = Array.prototype.slice.call(
            document.querySelectorAll(".mc-bulk-check:checked")
        );
        var ids = checked.map(function (c) { return c.value; });
        if (countEl) countEl.textContent = ids.length + " seleccionadas";
        if (idsInput) idsInput.value = ids.join(",");
        if (bar) bar.hidden = !document.body.classList.contains("bulk-mode");
    }

    if (toggleBtn) {
        toggleBtn.addEventListener("click", function () {
            document.body.classList.toggle("bulk-mode");
            updateBulk();
        });
    }

    document.addEventListener("change", function (ev) {
        if (ev.target && ev.target.classList.contains("mc-bulk-check")) {
            updateBulk();
        }
    });

    var cancelBtn = document.getElementById("mc-bulk-cancel");
    if (cancelBtn) {
        cancelBtn.addEventListener("click", function () {
            document.body.classList.remove("bulk-mode");
            document.querySelectorAll(".mc-bulk-check").forEach(function (c) {
                c.checked = false;
            });
            updateBulk();
        });
    }
})();
