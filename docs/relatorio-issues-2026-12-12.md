# Relatório de issues — larpcity/larp (2026-12-12)

Fonte: `gh issue list` no remoto padrão do `gh` (larpcity/larp). Não é o seu repositório (`origin` = iceboerg00/larp-amd, `lumegx` = gabztoo/LumeGX-RDNA1); é o upstream do porte.

## Visão geral
- **788 issues abertas**, criadas entre 05 e 12/12/2026 (pico de 258 em 09/12; ~100/dia nos demais).
- 491 `bug` (62%), 130 `enhancement` (16%).
- 431 ainda em `triage` (sem triagem); só 13 sem nenhum comentário.
- Por plataforma: `windows-nvidia` 382, `amd` 226, `linux-proton` 144, `intel-arc` 13.
- Estado do fluxo: `issue:reporter-action` 102 (esperando o autor), `issue:investigate` 75, `needs-logs` 50, `needs-evidence` 32, `fix-in-flight` 28.
- Objetivos: `goal:stability-crashes` 38, `goal:frame-pacing-perf` 26, `goal:input-audio-ux` 18, `goal:visual-accuracy` 15, `goal:security-ci` 9.

## Temas recorrentes (por palavra no título, podem se sobrepor)
| Tema | Issues |
|---|---|
| Crash / saída com código | ~122 |
| FPS / stutter / lentidão | ~96 |
| Linux / Proton | ~70 |
| Shader / pipeline | ~53 |
| FSR / DLSS / upscaling / frame gen | ~51 |
| Controle / input | ~45 |
| Device removed (0x887A0005/6, -2005270523) | ~36 |
| Black screen / hang / não abre | ~36 |
| Intro / logo / vídeo | ~26 |
| Memória / VRAM / alloc | ~23 |
| Áudio | ~18 |

## AMD (226 issues) — padrões
- **Device removed / DEVICE_HUNG (0x887A0006)**: #6332, #6220 (TDR determinístico com um acessório de arma), #6209 (RX 6800 XT), #6187 (7900 XT, estádio de tênis → proposta de `leave_out`), #6128 (ExecuteIndirect dos programas RT tracer).
- **Crashes de acesso inválido / pilha** em sessões longas na 7900 XTX: #6281, #6265; NULL write na 9070 XT: #6323; instrução ilegal em Ryzen 8700G: #6219; crash de startup em d3d12core: #6257.
- **Queda progressiva de FPS** na RX 9070 XT (v1.3.1-amd): #6150 (26→10 FPS após 12 min em 4K), #6076, #6062; 6900 XT 7–8 FPS: #6102; regressão geral v1.2.3→v1.2.4: #3285 (guarda-chuva, `fix-in-flight`).
- **VRAM em cartas de 8 GB**: #6252 (RX 6600M, CPU-bound e estouro em 1440p), #6001 (RX 6600, texturas borradas).
- **Frame generation** ainda ruim: #6339, #6263. **FSR 4 override quebrado**: #6344.
- **Input degradando em sessão longa**: #6099 (RX 6650 XT), #6103 (6700 XT).
- Otimização: #6046 (shaders de compute traduzidos usam 2–5× mais VGPRs que o console, RDNA 2).
- Planejamento: #6270 (candidatos a backport para AMD v1.3.2).

## Relevante para a sua RX 5700 XT (RDNA 1)
Só 2 issues citam RDNA 1, ambas do BC-250 (GFX1013) em Linux/RADV:
- **#3898** — sem `SV_Barycentrics` no driver; o patch de baricêntricas computadas (#684) resolve o branco/refusals, mas **texturas streamadas (portas, rostos, paredes) somem**, com ~17–20 fps. Mesma limitação do seu hardware (sem barycentrics/mesh shaders).
- **#4292** — crash `0x80000003` em `larp-image+0x3e42541`, ~55 s / frame 1581, registradores idênticos a cada vez (caminho determinístico), parece ligado a save/estado. Compare com a sua nota sobre `+0x4da6315` (levels.rpf danificado): vale checar se é o mesmo tipo de falha de fixup de recurso.
- Sem issues de Windows com RX 5700 XT; seus achados (exposição em interiores, CPU-bound no i3) não têm correspondência aberta.

## Issues `fix-in-flight` (28) de interesse
- Desempenho/VRAM: #5904 (floresta 100 ms/frame, 2 pipelines mesh+pixel), #3722 (`auto_stream_budget` trata UMA como VRAM dedicada), #2394 (cópias de depth só quando necessário), #5116 e #2498 (menu F10 e overlay de perf na thread de present: ~4,5 fps / picos de 15 ms), #3691 (DirectStorage re-infla zlib em toda leitura), #2444 (hash do store invalida o cache de texturas em edições só de performance).
- Visual: #5320 (franjas verdes/vermelhas na água com alias pool compartilhado, ligado automaticamente em placas <10 GiB), #2139 (lábios sem deformar).
- Outros: #6000 (escolha de GPU em multi-GPU), #3749 (HDR cai para SDR), #6157 (options.ini ignorado no Linux), #5160 (DLSS em RTX 5070 Ti).

## Qualidade do rastreio
- 50 issues esperam logs (`needs-logs`) e 32 evidência; o bot pede `bin\larp.exe zip-logs` e `LARP_D3D12_DRED=1` para device removed.
- Há duplicatas óbvias: #6351 repete #6348 (já fechada); vários "crash" com título genérico (28 títulos vazios após normalização); pedidos "ong fix please" sem conteúdo.
- Falhas de assert/unwrap viram issues automáticas ("Crash: closed with code …"), p.ex. #6342.

## Sugestões
1. Para o seu foco (5700 XT): acompanhar #3898 e #4292 e comparar a correção de texturas streamadas com o que você já tem de baricêntricas computadas.
2. Os itens de CPU/driver-thread (#5116, #2498, #3722, #3691) tocam as mesmas áreas que seu plano de i3 (`docs/plano-fps-i3-10105-rx5700xt.md`).
3. #6343 (`Host::zeros` guarda alocação falha para sempre) é um bug de robustez que pode afetar o seu hardware com VRAM de 8 GB.

*Contagens por tema são aproximadas (busca por palavras no título).*
