"""MCP do Discord para o Claude: age no servidor pelo bot.

O token fica em token.txt nesta pasta (ignorado pelo git). O Claude não lê esse arquivo.
"""
import pathlib

import httpx
from mcp.server.mcpserver import MCPServer

AQUI = pathlib.Path(__file__).parent
TOKEN = (AQUI / "token.txt").read_text().strip()
API = "https://discord.com/api/v10"
http = httpx.Client(base_url=API, headers={"Authorization": f"Bot {TOKEN}"}, timeout=30)
mcp = MCPServer("discord")


def chamar(metodo, rota, **kw):
    r = http.request(metodo, rota, **kw)
    if r.status_code >= 400:
        return {"erro": r.status_code, "detalhe": r.text}
    return r.json() if r.content else {"ok": True}


@mcp.tool()
def listar_servidores():
    """Servidores em que o bot está."""
    return [{"id": g["id"], "nome": g["name"]} for g in chamar("GET", "/users/@me/guilds")]


@mcp.tool()
def listar_canais(servidor_id: str):
    """Canais e categorias do servidor (tipo 0 = texto, 2 = voz, 4 = categoria)."""
    return [{"id": c["id"], "nome": c["name"], "tipo": c["type"], "pai": c.get("parent_id")}
            for c in chamar("GET", f"/guilds/{servidor_id}/channels")]


@mcp.tool()
def criar_canal(servidor_id: str, nome: str, tipo: int = 0, categoria_id: str = "", topico: str = ""):
    """Cria canal. tipo 0 = texto, 2 = voz, 4 = categoria, 5 = anúncios."""
    corpo = {"name": nome, "type": tipo}
    if categoria_id:
        corpo["parent_id"] = categoria_id
    if topico:
        corpo["topic"] = topico
    return chamar("POST", f"/guilds/{servidor_id}/channels", json=corpo)


@mcp.tool()
def editar_canal(canal_id: str, nome: str = "", topico: str = "", categoria_id: str = ""):
    """Renomeia, muda o tópico ou move o canal."""
    corpo = {k: v for k, v in (("name", nome), ("topic", topico), ("parent_id", categoria_id)) if v}
    return chamar("PATCH", f"/channels/{canal_id}", json=corpo)


@mcp.tool()
def apagar_canal(canal_id: str):
    """Apaga um canal (sem volta)."""
    return chamar("DELETE", f"/channels/{canal_id}")


@mcp.tool()
def listar_cargos(servidor_id: str):
    return [{"id": r["id"], "nome": r["name"], "cor": r["color"]} for r in chamar("GET", f"/guilds/{servidor_id}/roles")]


@mcp.tool()
def criar_cargo(servidor_id: str, nome: str, cor_hex: str = "99aab5", mencionavel: bool = True):
    return chamar("POST", f"/guilds/{servidor_id}/roles",
                  json={"name": nome, "color": int(cor_hex.lstrip("#"), 16), "mentionable": mencionavel})


@mcp.tool()
def dar_cargo(servidor_id: str, usuario_id: str, cargo_id: str):
    return chamar("PUT", f"/guilds/{servidor_id}/members/{usuario_id}/roles/{cargo_id}")


@mcp.tool()
def enviar_mensagem(canal_id: str, texto: str):
    """Envia mensagem (até 2000 caracteres)."""
    return chamar("POST", f"/channels/{canal_id}/messages", json={"content": texto})


@mcp.tool()
def ler_mensagens(canal_id: str, quantidade: int = 20):
    msgs = chamar("GET", f"/channels/{canal_id}/messages", params={"limit": min(quantidade, 100)})
    return [{"id": m["id"], "autor": m["author"]["username"], "texto": m["content"]} for m in msgs]


@mcp.tool()
def fixar_mensagem(canal_id: str, mensagem_id: str):
    return chamar("PUT", f"/channels/{canal_id}/pins/{mensagem_id}")


@mcp.tool()
def apagar_mensagem(canal_id: str, mensagem_id: str):
    return chamar("DELETE", f"/channels/{canal_id}/messages/{mensagem_id}")


if __name__ == "__main__":
    mcp.run()
