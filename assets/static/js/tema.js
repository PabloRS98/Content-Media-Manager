(function () {
    "use strict";
    var saved = "vintage-dark";
    try {
        saved = localStorage.getItem("mc_theme") || document.documentElement.getAttribute("data-theme") || "vintage-dark";
    } catch (e) { /* storage blocked */ }
    if (saved === "dark") saved = "vintage-dark";
    if (saved === "light") saved = "vintage-light";
    document.documentElement.setAttribute("data-theme", saved);
})();
