"""Relaciona listas, chamadas do jogo e envios sem misturar os relógios de CPU e GPU."""

import argparse
import csv
from collections import Counter, defaultdict
from pathlib import Path
from statistics import median

HEADER = "event,tag,tid,cpu_ns,list,call,host,card,queue,x,y,z,w".split(",")


def analisar(arquivo):
    linhas = csv.reader(arquivo)
    if next(linhas, None) != HEADER:
        raise ValueError("Use o arquivo frame-timeline.csv.links.csv")
    chamadas, partes, fechamentos, cortes = {}, {}, {}, {}
    grupos, listas, lacunas = defaultdict(list), defaultdict(list), defaultdict(list)
    donos, contagem = {}, Counter()
    for evento, *valores in linhas:
        tag, tid, tempo, lista, chamada, host, card, fila, x, y, z, w = map(int, valores)
        if evento == "lost":
            blocos, perdas = 1, x
            for linha in linhas:
                if linha and linha[0] == "lost":
                    blocos += 1
                    perdas += int(linha[9])
            raise ValueError(
                f"Captura incompleta, {perdas} eventos perdidos em {blocos} blocos. "
                "Não é possível atribuir lacunas a listas individuais. "
                "Use comparar_fps.py com --marcas-completas para os totais do play.log."
            )
        if evento == "execute":
            chamadas[chamada] = (tag, tempo)
        elif evento == "part":
            # Uma gravação pode ser reapresentada. Nunca escolher por proximidade de tempo.
            if lista in partes and partes[lista][0] != chamada:
                partes[lista] = (0, 0)
            else:
                partes[lista] = (chamada, z)
        elif evento in ("cut_wait", "cut_write"):
            cortes[lista] = x
        elif evento == "close":
            fechamentos[lista] = (x, tempo, tid, y)
        elif evento == "run" and z:
            listas[host].append((lista, y))
        elif evento == "send":
            grupos[host].append((tempo, card, fila, x))
            chave = (fila, card)
            donos[chave] = host if donos.get(chave, host) == host else 0
        elif evento in ("gap", "unknown", "inside"):
            contagem[evento] += 1
            if not z:
                contagem["sem_frequencia"] += 1
            elif evento == "gap":
                lacunas[fila, card].append((x * 1000 / z, y * 1000 / z, w))
    resultado = []
    for host, itens in listas.items():
        if not grupos.get(host):
            contagem["sem_envio"] += 1
            continue
        ids = {partes.get(lista, (0, 0))[0] for lista, _ in itens}
        if len(ids) != 1 or next(iter(ids)) not in chamadas:
            contagem["chamada_ambigua"] += 1
            continue
        chamada = ids.pop()
        tag, entrada = chamadas[chamada]
        envios = sorted(grupos[host])
        primeira, card, fila, _ = envios[0]
        if not card or donos[fila, card] != host or any(g[1:3] != (card, fila) for g in envios):
            contagem["envio_ambiguo"] += 1
            continue
        # O primeiro grupo pode conter apenas listas auxiliares. Localizar o que contém
        # a última lista do jogo, incluindo os prelúdios na numeração de posições.
        ultima_posicao = max(posicao for _, posicao in itens)
        acumulado = 0
        for instante, _, _, tamanho in envios:
            acumulado += tamanho
            if acumulado > ultima_posicao:
                break
        else:
            contagem["sem_envio"] += 1
            continue
        tempos = []
        for lista, _ in itens:
            visitadas = set()
            while lista in cortes:
                if lista in visitadas:
                    raise ValueError("Ciclo entre partes da mesma gravação")
                visitadas.add(lista)
                lista = cortes[lista]
            if lista in fechamentos and fechamentos[lista][0]:
                tempos.append((*fechamentos[lista], lista))
        if len(tempos) != len(itens):
            contagem["sem_fechamento"] += 1
            continue
        inicio = min(t[0] for t in tempos)
        _, fim, tid, comandos, ultima = max(tempos, key=lambda t: t[1])
        intervalos = lacunas.get((fila, card))
        if not intervalos:
            contagem["sem_lacuna_mensuravel"] += 1
            continue
        resultado.append(dict(
            tag=tag, chamada=chamada, host=host, card=card, fila=fila,
            ultima=ultima, thread=tid, comandos=comandos,
            retida=max(partes[lista][1] for lista, _ in itens),
            producao_ms=(fim - inicio) / 1e6, entrega_ms=(entrada - fim) / 1e6,
            preparo_ms=(primeira - entrada) / 1e6, ate_ultima_ms=(instante - entrada) / 1e6,
            pendente_ms=sum(g[0] for g in intervalos), enviado_ms=sum(g[1] for g in intervalos),
            esperas="|".join(str(v) for v in sorted({g[2] for g in intervalos})),
        ))
    contagem["vinculadas"] = len(resultado)
    return sorted(resultado, key=lambda r: -r["pendente_ms"]), contagem


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("arquivo", type=Path, help="Pasta da rodada ou CSV auxiliar")
    args = parser.parse_args()
    caminho = args.arquivo
    if caminho.is_dir():
        caminho = caminho / "frame-timeline.csv.links.csv"
    try:
        with caminho.open(encoding="utf-8") as arquivo:
            linhas, contagem = analisar(arquivo)
    except (OSError, ValueError) as erro:
        parser.error(str(erro))
    print(dict(contagem))
    for fila in sorted({r["fila"] for r in linhas}):
        atrasos = [r for r in linhas if r["fila"] == fila and r["pendente_ms"] > 0]
        if atrasos:
            print(f"Fila {fila}, {len(atrasos)} envios com tempo pendente. Medianas em ms por envio")
            for campo in ("pendente_ms", "producao_ms", "entrega_ms", "preparo_ms", "ate_ultima_ms"):
                print(f"  {campo}  {median(r[campo] for r in atrasos):.3f}")
    if linhas:
        destino = caminho.with_suffix(".resumo.csv")
        with destino.open("w", newline="", encoding="utf-8") as arquivo:
            saida = csv.DictWriter(arquivo, fieldnames=linhas[0].keys())
            saida.writeheader()
            saida.writerows(linhas)
        print(destino)
