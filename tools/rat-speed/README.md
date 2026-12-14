# Perfil experimental de renderização para RX 5700 XT

O perfil compila uma variante do Larp local usando o código da rat-speed no commit `2d0f5907cdf52a08c047a23086387227fb162093`. O arquivo `sources.txt` identifica a origem e o destino de cada arquivo importado. O patch conserva a pré-carga seletiva local, a correção do espelho e os dois caminhos de iluminação. O código original da árvore de trabalho permanece disponível para o build normal. Alterações locais nos módulos substituídos pelo manifesto, incluindo alguns contadores e experimentos de CPU, não entram nessa variante.

## Compilação

Use o PowerShell de desenvolvedor do Visual Studio x64 com Python, Rust, Git e DXC disponíveis, na raiz do projeto. É preciso ter o commit acima no repositório de origem e um launcher local já configurado em `target/release`.

```powershell
.\tools\rat-speed\build.ps1 -Source 'E:\LumeGX-RDNA1' -Name rat-speed -Test
```

O comando monta a árvore em `target/rat-speed`, testa as bibliotecas, compila em release e verifica o launcher com `--dry-run`. Escolha outro nome para repetir sem sobrescrever o primeiro build. Para gerar só o código adaptado, use `python tools/rat-speed/prepare.py --name outra-variante`. Se o patch conflitar com alterações futuras do código local, o processo para antes de publicar a árvore.

Abra `target/rat-speed/target/release/larp-launcher.exe` para rodar a variante. Para voltar ao perfil normal, use o launcher original. Os dois launchers usam o mesmo diretório de saves e preferências do usuário. A sessão automática de benchmark, separadamente, usou cópias dos dados. O cache de shaders é sensível ao código do tradutor, então o primeiro carregamento pode levar vários minutos. O executável, a pasta de shaders compilados e o launcher formam um conjunto. Copiar só o executável para o diretório antigo pode reativar o shader de sombras antigo.

## Opções

- O perfil usa lotes de 128 e dois blocos de 128 MiB para registros de geometria. A alocação pode aumentar a pressão de VRAM. Use `LARP_MESH_HALVES=0` para testar um bloco.
- `LARP_MESH_DIRECT_BATCH=0` e `LARP_MESH_CLAMP_FOLD=0` isolam o agrupamento de despachos diretos e de preparação dos argumentos.
- `LARP_RECORDS_CORNER_WEIGHTS=1` passa os pesos dos cantos pelo estágio de vértices onde possível. A versão também traz as otimizações do tradutor, descarte antecipado de primitivas, o novo histograma de exposição e a tradução das cascatas de sombras.
- `LARP_SCREEN_PROBES=title` mantém o preenchimento local, os reflexos, o brilho e as sombras de contato do projeto. `LARP_FOG_LOCAL_LIGHTS=1` preserva o brilho das lâmpadas na neblina.
- `LARP_SCREEN_PROBES=fast` seleciona a alternativa de luz indireta por profundidade e histórico. Ela muda a iluminação e substitui o passe local. Não há garantia de equivalência visual. Evite comparar os dois modos misturando as medições.


## Testes de 14 de dezembro de 2026

A variante pronta está em `target/rat14/target/release/larp-launcher.exe`. O launcher original continua disponível. O teste do launcher foi feito com `--dry-run`. Os testes de jogo executaram o renderizador diretamente em cópias do mesmo save, com saída 1080p, DLSS Qualidade a 1280×720, geração de quadros desligada, tráfego e pedestres a 50%. A validação das bibliotecas da variante regenerada teve 263 testes aprovados, 18 ignorados e nenhuma falha.

As linhas de [medicoes.csv](medicoes.csv) são janelas de aproximadamente cinco segundos com pelo menos 1.500 chamadas por quadro, encerradas entre 26 e 112 segundos após o marcador do primeiro passe de iluminação. O FPS agregado divide a soma de quadros pela duração total estimada a partir dos registros. A tabela usa medianas das chamadas e dos percentis 95 por janela. A coluna de pior quadro inclui travadas isoladas. Campos vazios indicam métricas indisponíveis. A rodada C foi executada sem a instrumentação detalhada da GPU. A rodada E usa o marcador do passe alternativo.

| Rodada | Perfil | FPS | Chamadas/quadro | P95 em ms | Pior quadro em ms |
|---|---|---:|---:|---:|---:|
| night14b | Original | 13,00 | 7.312 | 105,3 | 303,9 |
| rat14a | Local | 19,33 | 3.123 | 56,1 | 862,6 |
| rat14b | Local | 20,00 | 2.452 | 54,5 | 282,5 |
| rat14c | Local | 14,02 | 5.993 | 83,2 | 311,0 |
| rat14e | Luz alternativa | 13,45 | 6.148 | 93,6 | 288,0 |

A carga mudou bastante entre execuções. Apenas uma janela entre a referência e C coincidiu dentro de 6 segundos e 5% de chamadas. Não é possível atribuir a diferença ao código. Entre C e E houve 12 pares semelhantes, com 6 vitórias de cada lado. A instrumentação também difere. A rodada E registrou mediana de 37,73 ms de trabalho gráfico e 22,51 ms entre listas aguardando envio. Isso sugere investigar a preparação e o envio de comandos na cena pesada. O tempo de espera não representa ganho garantido.

Os logs de A a C confirmaram sombras de contato, reflexos e brilho ativos. A tradução de sombras e o histograma mudaram e não houve comparação visual quadro a quadro. Todas as execuções, inclusive a referência, tiveram os mesmos 30 avisos de shaders e 17 registros de leitura de memória sob controle da GPU. A causa desses registros continua em aberto. Os testes foram encerrados pelo controlador após a coleta, com encerramento forçado se a janela não fechasse em 16 segundos.
