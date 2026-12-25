(function () {
    "use strict";

    var dataEl = document.getElementById("mc-stats-data");
    if (dataEl && typeof Chart !== "undefined") {
        try {
            var data = JSON.parse(dataEl.textContent || "{}");
            var typeCanvas = document.getElementById("mc-chart-type");
            if (typeCanvas && data.by_type) {
                var tLabels = Object.keys(data.by_type);
                var tVals = tLabels.map(function (k) { return data.by_type[k]; });
                new Chart(typeCanvas, {
                    type: "doughnut",
                    data: {
                        labels: tLabels,
                        datasets: [{
                            data: tVals,
                            backgroundColor: ["#d6a24c", "#e0796b", "#6fb5b5", "#e38ba8", "#b49bd6", "#a8bd73", "#c497c4"]
                        }]
                    },
                    options: {
                        responsive: true,
                        plugins: { legend: { position: "bottom" } }
                    }
                });
            }
            var stCanvas = document.getElementById("mc-chart-status");
            if (stCanvas && data.by_status) {
                var sLabels = Object.keys(data.by_status);
                var sVals = sLabels.map(function (k) { return data.by_status[k]; });
                new Chart(stCanvas, {
                    type: "bar",
                    data: {
                        labels: sLabels,
                        datasets: [{
                            label: "Obras",
                            data: sVals,
                            backgroundColor: "#d9a83e"
                        }]
                    },
                    options: {
                        responsive: true,
                        plugins: { legend: { display: false } }
                    }
                });
            }
        } catch (e) { /* JSON inválido */ }
    }

    // Descarga PNG del Wrapped sin librerías externas
    var dlBtn = document.getElementById("mc-wrapped-download");
    if (dlBtn) {
        dlBtn.addEventListener("click", function () {
            var year = dlBtn.getAttribute("data-year") || "";
            var total = dlBtn.getAttribute("data-total") || "0";
            var streak = dlBtn.getAttribute("data-streak") || "0";
            var canvas = document.createElement("canvas");
            canvas.width = 1080;
            canvas.height = 1080;
            var ctx = canvas.getContext("2d");
            ctx.fillStyle = "#140b05";
            ctx.fillRect(0, 0, 1080, 1080);
            ctx.strokeStyle = "#d9a83e";
            ctx.lineWidth = 6;
            ctx.strokeRect(48, 48, 984, 984);
            ctx.fillStyle = "#d9a83e";
            ctx.font = "bold 46px Georgia, serif";
            ctx.textAlign = "center";
            ctx.fillText("MEDIA CATALOG — " + year, 540, 220);
            ctx.fillStyle = "#f3e6c8";
            ctx.font = "bold 160px Georgia, serif";
            ctx.fillText(total, 540, 520);
            ctx.font = "42px sans-serif";
            ctx.fillStyle = "#d3bf98";
            ctx.fillText("obras completadas", 540, 590);
            ctx.fillText("Racha máxima: " + streak + " días", 540, 720);
            var a = document.createElement("a");
            a.download = "media-catalog-resumen-" + year + ".png";
            a.href = canvas.toDataURL("image/png");
            a.click();
        });
    }
})();
