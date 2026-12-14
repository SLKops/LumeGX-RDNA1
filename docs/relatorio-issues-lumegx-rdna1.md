# Relatório de issues — gabztoo/LumeGX-RDNA1 (2026-12-12)

**31 issues** (29 abertas, 2 fechadas), de 09 a 12/12/2026. 12 têm comentários; a maioria dos crashes vem do formulário automático do launcher e sem comentário.

## Resumo por tipo
| Tipo | Qtde | Issues |
|---|---|---|
| Crash: device removed `0x887A0006` ("no breadcrumbs", 0x887A0004) | 8 | #6, #10, #12, #21, #22, #26, #29, #32 |
| Crash: `WaterTarget` sem readback buffer | 5 | #4, #5, #15, #17, #24 |
| Crash: exceção 0xc0000005 (acesso inválido) | ~7 | #7, #19, #23, #27, #31 e outras |
| Crash: 0x80000003 (breakpoint) | ~4 | #9, #14, #18, #20 e outras |
| Relatos de funcionamento / desempenho | 6 | #2, #13, #16, #28, #30 e #1 (agradecimento, fechada) |
| Bug com trailer na missão do piloto | 1 | #11 |

## Hardware e versão (onde informado)
- GPUs: RX 5700 XT 11, RX 5600 XT 5, RX 580 2048SP 2, RX 5500 XT 2, Intel UHD 2 (!), RX Vega 1, RX 5700 1; 7 sem informação.
- Versões: 1.0.7 (4), 1.0.6 (8), 1.0.5 (1), 1.0.4 (4), 1.0.3 (6), 1.0.2 (1).
- Os device removed e os acessos inválidos mais recentes são todos da **1.0.6/1.0.7**, ou seja, não sumiram com a versão nova.

## Padrões que se repetem
1. **Device removed após poucas submissões** (4 a 11 submissões / 123 a 275 listas, sempre "no breadcrumbs"): afeta 5700 XT (#29, #26), 5600 XT (#32, #21) e 5500 XT (#22). Cedo na carga, sem DRED. Pedir `LARP_D3D12_DRED=1` e o zip de logs resolveria a origem; nenhuma issue tem o diagnóstico.
2. **`WaterTarget`** (#4, #5, #15, #17, #24): "no host copy of the texture; stopping". Inclui as duas com Intel UHD e uma RX 580. Parece um caminho de readback da água que não tem fallback; falha determinística, vale tratar como bug do código e não como falha de hardware.
3. **Offsets repetidos**: `+0x4da6315` (#14, #18) é o crash que você já tem anotado como `levels.rpf` danificado (falha do dstorage zlib). `+0x2279daa` (#9, #20), `+0x3de5030` (#7, #19) também aparecem em dobro. Os demais offsets (`0x23cf683`, `0x577d579`, `0x7b5799`, `0x3de5cea`, `0x2215c35`) aparecem uma vez.
4. **`+0x23cf683` (#31, RX 5600 XT, escrita em NULL)** é o mesmo offset da issue upstream larpcity/larp#6323 (RX 9070 XT, "write to NULL … sempre depois de LA…"), então é um bug comum ao motor, não só do RDNA 1.

## Desempenho relatado
- RX 5700 XT: ~10–15 fps, ~30 com frame gen (#28). Um usuário externo (SonicRaT) diz chegar a 30 fps em interiores e 26–28 na cidade com HelixSR DLSS num fork próprio e se ofereceu para mandar PR; você respondeu "pode mandar".
- Xeon v4 + 5700 XT: 9 fps (#27, comentário).
- RX 5500 4 GB: 4–8 fps (#30), falta de VRAM.
- #2 (a mais discutida, 10 comentários): ajuste de settings.ini (saída 1080p + FSR performance) dobra o FPS; você já publicou a 1.0.4 com correção dos blocos escuros na água (`LARP_ALIAS_CLEAR_UAV`).
- Aprovação: #13, #16 (funciona bem em 5700 XT / 5600 XT), #1 (agradecimento).

## Pontos de atenção
- **#11**: crash ao entrar num trailer na missão do piloto, 3 comentários. Bate com o seu registro do crash `mesh 95a773fcf109943d` (device removed no compute de records).
- **Intel UHD** (#4, #15) e RX 580/Vega estão fora do alvo declarado (RDNA 1); responder pedindo que usem o build certo ou marcar como fora de escopo.
- Nenhuma issue tem label nem triagem, e nada foi respondido pelo bot; as 8 de device removed e as 5 de WaterTarget merecem agrupar (uma issue-guarda-chuva cada) e fechar como duplicatas.

## Sugestões de próximos passos
1. Tratar `WaterTarget` sem readback (5 relatos, determinístico).
2. Reproduzir o device removed "após 4–11 submissões" com DRED na 5700 XT: é o crash mais comum (8 relatos) e ainda ocorre na 1.0.7.
3. Pedir a SonicRaT o PR com as mudanças do HelixSR/5700 XT.
