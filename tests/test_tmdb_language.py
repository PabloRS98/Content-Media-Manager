"""El idioma de TMDB se aplica también a los géneros y a la ficha al añadir un título."""
import httpx
import pytest

from app.config import Settings, settings
from app.services import tmdb


@pytest.mark.parametrize("value,expected", [(None, "es-ES"), ("", "es-ES"), ("en-US", "en-US")])
def test_idioma_tmdb_opcional(monkeypatch, value, expected):
    if value is None:
        monkeypatch.delenv("TMDB_LANGUAGE", raising=False)
    else:
        monkeypatch.setenv("TMDB_LANGUAGE", value)
    assert Settings(_env_file=None).tmdb_language == expected


@pytest.mark.parametrize("tipo,endpoint", [("pelicula", "movie"), ("serie", "tv")])
def test_buscar_y_cargar_en_el_mismo_idioma(client, monkeypatch, tipo, endpoint):
    monkeypatch.setattr(settings, "tmdb_api_key", "test")
    monkeypatch.setattr(tmdb, "_genre_cache", {})
    peticiones = []

    def get(url, *, params, timeout):
        idioma = params["language"]
        ruta = url.removeprefix(tmdb.BASE_URL)
        peticiones.append((ruta, idioma))
        if ruta.startswith("/search/"):
            datos = {"results": [{"id": 42, "title": "Dune", "name": "Dune", "genre_ids": [12]}]}
        elif ruta.startswith("/genre/"):
            datos = {"genres": [{"id": 12, "name": "Adventure" if idioma == "en-US" else "Aventura"}]}
        else:
            datos = {}
        return httpx.Response(200, json=datos, request=httpx.Request("GET", url))

    monkeypatch.setattr(httpx, "get", get)
    for idioma, genero in [("es-ES", "Aventura"), ("en-US", "Adventure")]:
        monkeypatch.setattr(settings, "tmdb_language", idioma)
        peticiones.clear()
        respuesta = client.get("/buscar", params={"tipo": tipo, "q": "Dune"})
        assert respuesta.status_code == 200
        assert "Dune" in respuesta.text and genero in respuesta.text
        rutas = [f"/search/{endpoint}", f"/genre/{endpoint}/list", "/find/tt1234567", f"/{endpoint}/42"]
        tmdb.find_by_imdb_id("tt1234567", tipo)
        if tipo == "pelicula":
            tmdb.get_movie_details("42")
        else:
            tmdb.get_tv_details("42")
            tmdb.fetch_tv_episodes("42", [1])
            rutas.append("/tv/42/season/1")
        assert peticiones == [(ruta, idioma) for ruta in rutas]
