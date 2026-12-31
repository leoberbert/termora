# Baseline do COSMIC Terminal original

Revisão `82c36f04fb0c6f1121947234a0682dab4ee7dd16`, `cosmic-term 1.12.0`. Checkout destacável, `Cargo.lock` original e sem alterações no código. Linux x86_64, Rust/Cargo 1.100.1, Xeon E5-2640 v3, NVIDIA RTX 3060 (driver 620.85.02), niri 26.04 sob Wayland. O X11 observado é **Xwayland no niri**, não Xorg. Binário release: 61.464.384 bytes, sem stripping adicional por esta análise.

## Build e testes

| Comando | Resultado observado |
|---|---|
| `cargo build --locked --release -j 8` | Build original concluído, 4 min 56 s |
| `cargo test --locked --release --all-targets --all-features -j 8` | 12 passaram, 0 falharam: scroll/autoscroll e desenho de bordas/divisores |
| `target/release/cosmic-term --version` | `cosmic-term 1.12.0` |

Os testes acima não cobrem a interface profissional, rede ou portabilidade. Tempos de compilação são resultados deste host/cache, não metas.

## Startup, idle e saída PTY

Cada célula tem **mediana [mín.–máx.]**. Um processo, uma janela e um PTY por rodada. CPU é porcentagem de **um núcleo**, arredondada pela resolução do contador do kernel; `0` não implica CPU literalmente nula.

| Ambiente e renderer forçado | Rodadas | Janela pronta (ms) | RSS idle (MiB) | CPU idle (%) | Lote PTY até título final (ms) | CPU do app no lote (ms) | RSS após lote (MiB) |
|---|---:|---:|---:|---:|---:|---:|---:|
| Wayland, `wgpu` | 5 | 585 [551–809] | 222,7 [221,8–222,7] | 0,0 [0,0–0,5] | 127 [96–155] | 150 [130–170] | 253,3 [252,3–253,4] |
| Wayland, `tiny-skia` | 3 | 157 [145–166] | 45,7 [45,6–45,9] | 0,0 [0,0–0,0] | 124 [122–155] | 160 [150–190] | 76,0 [76,0–76,3] |
| Xwayland, `wgpu` | 3 | 575 [569–666] | 183,5 [183,5–184,0] | 0,0 [0,0–0,5] | 99 [99–104] | 120 [100–120] | 214,2 [214,1–214,5] |

**Protocolo para repetir:** lançar `cosmic-term --no-daemon -e /bin/sh -c '<programa de teste>'` em `dbus-run-session`, com diretórios `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME` e `XDG_STATE_HOME` novos a cada rodada. Manter `XDG_RUNTIME_DIR` para alcançar o compositor. Remover `DISPLAY` para Wayland ou `WAYLAND_DISPLAY`/`WAYLAND_SOCKET` para Xwayland; fixar `ICED_BACKEND=wgpu` ou `tiny-skia`. O shell verifica `isatty` na entrada/saída e `TERM=xterm-256color`, e publica um título OSC 0 único. Relógio monotônico da criação do processo à primeira leitura do título via `niri msg --json windows` (filtrada por PID) ou `xprop -name` (título único); amostragem com pausa de 15 ms. Após 300 ms de acomodação, amostrar `/proc/<pid>/status` (`VmRSS`) e `/proc/<pid>/stat` (`utime+stime`) nos extremos de 2 s de idle. Por FIFO, iniciar 12 mil linhas ASCII com número em ANSI e payload fixo; terminar com segundo OSC 0, observar o título e repetir leitura de contadores. Por FIFO, pedir saída e confirmar código zero e desaparecimento do PID do filho. O tempo do lote inclui a observação do título, **não** é latência de entrada nem tempo de apresentação do último frame.

Nas 11 rodadas, o shell recebeu PTY, a janela refletiu ambos os títulos e app/filho encerraram. Em uma sonda adicional no Wayland, o mesmo fluxo funcionou com um **bus privado sem autoativação de serviços**, sem daemon COSMIC, portal ou Secret Service naquele bus. Em 40 lotes de 4 mil linhas, com pausas de 50 ms, foram 3.112 ms até o título final e 1.460 ms de CPU do app. `nvidia-smi pmon -s um -c 2` identificou o PID do terminal com **41 MB de VRAM** nas duas amostras; o driver não retornou porcentagem de utilização. Isso confirma o caminho GPU nesse ensaio, não mede ocupação nem implica GPU sempre ativa no modo padrão. A sonda foi encerrada sem filho remanescente.

## Fase 1 — identidade independente

Medido no mesmo host e protocolo, na mesma sessão, com o binário `termora` (sem alteração em PTY, renderer ou eventos) alternado com o `/usr/bin/cosmic-term` 1.12.0 instalado como referência contemporânea. Mediana [mín.–máx.].

| Binário · ambiente | Janela pronta (ms) | RSS idle (MiB) | CPU idle (%) | Lote PTY (ms) | RSS após lote (MiB) |
|---|---:|---:|---:|---:|---:|
| termora · Wayland `wgpu` (n=5) | 578 [552–874] | 222,1 [221,1–222,9] | 0,0 [0,0–0,5] | 125 [96–148] | 252,8 [252,1–253,6] |
| cosmic-term · Wayland `wgpu` (n=5) | 597 [546–626] | 221,5 [219,7–221,5] | 0,0 [0,0–0,5] | 125 [101–128] | 252,1 [250,4–252,3] |
| termora · Wayland `tiny-skia` (n=3) | 173 [148–178] | 45,9 [45,6–45,9] | 0,0 | 129 [126–130] | 76,2 [76,0–76,2] |
| cosmic-term · Wayland `tiny-skia` (n=3) | 153 [149–158] | 44,2 [44,2–44,5] | 0,0 | 126 [125–129] | 74,7 [74,6–74,9] |
| termora · Xwayland `wgpu` (n=3) | 579 [574–609] | 183,0 [182,4–183,9] | 0,0 | 113 [111–115] | 213,6 [213,0–214,5] |
| cosmic-term · Xwayland `wgpu` (n=3) | 587 [576–625] | 182,7 [182,7–183,0] | 0,0 | 112 [88–114] | 213,4 [213,3–213,6] |

| Etapa | Duração |
|---|---|
| `cargo build --locked --release -j 8`, cache frio de crates e alvo novo | 4 min 29 s (baseline original: 4 min 56 s) |
| Rebuild incremental após ajuste do script de build | 27,7 s |
| `cargo test --locked --release --all-targets --all-features` (12 testes) | ≈ 5 s com o alvo já compilado |
| `cargo clippy --locked --all-targets --all-features -- -D warnings` (perfil dev, alvo novo) | 65 s, sem avisos |
| `cargo fmt --all -- --check` | aprovado |
| Sonda de coexistência, 3 cenários com 2 aplicativos simultâneos | 5,4 s |

Conclusão: sem regressão mensurável. A única diferença observada além da dispersão é +1,4 a +1,5 MiB de RSS no backend de software, contra um binário do sistema compilado separadamente; não foi atribuída a uma causa e deve ser revisitada se se repetir. Encerramento limpo (código 0, sem filho restante) em todas as 22 rodadas; `exit_ms` tem resolução de ~50 ms.

## Fase 2 — gerenciador de sessões

Mesmo protocolo e host; as três variantes foram intercaladas rodada a rodada. `termora` usa o painel oculto (padrão) e catálogo vazio; `termora-panel-1000` abre com o painel visível e um catálogo de 1.000 sessões em 50 pastas (2 níveis). Referência: `/usr/bin/cosmic-term` 1.12.0. Mediana [mín.–máx.].

| Caso · ambiente | Janela pronta (ms) | RSS idle (MiB) | CPU idle (%) | Lote PTY (ms) |
|---|---:|---:|---:|---:|
| cosmic-term · Wayland `wgpu` (n=5) | 570 [554–822] | 221,5 [220,2–221,7] | 0,0 [0,0–1,0] | 122 [103–148] |
| termora · Wayland `wgpu` (n=5) | 599 [582–634] | 223,4 [223,1–223,8] | 0,5 [0,0–1,0] | 128 [99–150] |
| termora + painel 1.000 · Wayland `wgpu` (n=5) | 614 [593–653] | 230,5 [229,6–230,8] | 0,0 [0,0–0,5] | 101 [96–126] |
| cosmic-term · Wayland `tiny-skia` (n=3) | 145 [145–155] | 44,5 [44,5–44,6] | 2,0 [1,0–2,5] | 124 [108–127] |
| termora · Wayland `tiny-skia` (n=3) | 160 [150–164] | 46,4 [46,3–46,5] | 2,0 [1,5–2,5] | 127 [122–130] |
| termora + painel 1.000 · Wayland `tiny-skia` (n=3) | 204 [202–204] | 53,7 [53,6–53,8] | 2,0 [1,5–2,0] | 97 [96–123] |
| cosmic-term · Xwayland `wgpu` (n=3) | 537 [536–665] | 182,7 [182,7–182,8] | 0,0 | 114 [112–132] |
| termora · Xwayland `wgpu` (n=3) | 560 [545–570] | 184,5 [184,3–185,1] | 0,0 | 109 [108–124] |
| termora + painel 1.000 · Xwayland `wgpu` (n=3) | 596 [587–613] | 192,5 [191,6–192,7] | 0,0 | 107 [66–107] |

| Etapa | Duração |
|---|---|
| `cargo build --locked --release` incremental (só `termora`) | 32 s; a primeira compilação com `rusqlite`/SQLite embutido foi 2 min 3 s |
| `cargo test --locked --release --all-targets --all-features` (24 testes, alvo compilado) | 6 s; 0,01 s de execução |
| `cargo clippy -D warnings` | sem avisos |
| Micro-benchmark `perf_rows_large_catalog` (10.000 sessões, 200 pastas, release) | 3,3 ms por cálculo da árvore; 3,8 ms com filtro (antes da otimização: 23,6 ms com filtro) |
| Binário release | 64,9 MB (Fase 1: 61,5 MB) |

Leitura dos números:

- **Painel oculto:** janela e lote PTY ficam dentro da dispersão da referência. RSS em repouso +1,9 MiB (`wgpu`) e +1,9 MiB (`tiny-skia`) acima do cosmic-term; na Fase 1 a diferença era +0,6 a +1,4 MiB. Uma primeira versão abria o SQLite já na inicialização e custava +4,3 MiB; passou a abrir o banco somente quando o painel é exibido. O restante não foi atribuído; o binário cresceu 3,4 MB, principalmente pelo SQLite embutido.
- **Painel visível com 1.000 sessões:** +15 a +60 ms até a janela (carga do catálogo e construção dos widgets) e +7 a +8 MiB de RSS. O lote PTY ficou igual ou menor e o RSS depois do lote é menor, porque o painel estreita o terminal (menos colunas no scrollback); não comparar essa linha com as outras.
- **Custo por quadro:** a árvore é recalculada só quando catálogo, filtro ou expansão mudam. Calcular a árvore a cada `view`, como na primeira versão, custaria cerca de 3 ms por quadro com 10.000 sessões.
- **`tiny-skia` em Xwayland:** tanto o cosmic-term instalado quanto o termora abortam ("Visual 0x70 does not use softbuffer's pixel format") neste host; problema do backend de software do upstream, não medido.

## Fase 3 — conexões SSH

Mesmo host. Baseline de interface intercalada rodada a rodada com `/usr/bin/cosmic-term` 1.12.0, binário com SSH, painel oculto. Mediana [mín.–máx.].

| Caso · ambiente | Janela pronta (ms) | RSS idle (MiB) | CPU idle (%) | Lote PTY (ms) | RSS após lote (MiB) |
|---|---:|---:|---:|---:|---:|
| cosmic-term · Wayland `wgpu` (n=10) | 579 [547–840] | 221,5 [220,7–221,8] | 0,0 [0,0–0,5] | 122 [93–129] | 252,1 [251,4–252,5] |
| termora · Wayland `wgpu` (n=10) | 569 [556–612] | 223,7 [223,2–223,9] | 0,0 | 126 [96–145] | 254,3 [253,8–254,6] |
| cosmic-term · Wayland `tiny-skia` (n=3) | 152 [149–155] | 44,6 [44,5–44,7] | 0,0 [0,0–0,5] | 126 [103–127] | 74,9 [74,9–75,0] |
| termora · Wayland `tiny-skia` (n=3) | 169 [168–175] | 46,8 [46,6–46,8] | 0,0 [0,0–0,5] | 124 [124–137] | 77,1 [76,8–77,1] |
| cosmic-term · Xwayland `wgpu` (n=3) | 585 [530–589] | 182,7 [181,4–182,9] | 0,5 [0,0–0,5] | 99 [98–125] | 213,4 [212,0–213,6] |
| termora · Xwayland `wgpu` (n=3) | 571 [569–583] | 184,7 [183,8–184,9] | 0,0 [0,0–0,5] | 106 [98–124] | 215,4 [214,4–215,5] |

Tempo de conexão SSH (sshd local em 127.0.0.1, ed25519). App: do início do `ssh` ao aviso do `LocalCommand`, valor exibido na barra de estado. CLI: `/usr/bin/ssh` até um `LocalCommand` que grava o horário.

| Caso | termora (n=6) | OpenSSH na CLI (n=12) |
|---|---:|---:|
| Chave sem passphrase | 134 ms [134–144] | 136 ms [134–137] |
| Chave com passphrase, segredo via askpass | 480 ms [449–510] (keyring) | 464 ms [403–505] (script) |

| Medida | Resultado |
|---|---|
| Custo do gancho `LocalCommand` (`ssh … true` completo, n=15) | sem gancho 133 ms; `/bin/true` 136 ms; `termora --ssh-established` 140 ms (+6 ms, dos quais 3,5 ms são o próprio binário auxiliar) |
| Leitura do segredo no keyring privado (`secret-tool lookup`, n=10) | 19 ms [16–23]; ocorre antes do início do ssh e não entra no tempo exibido |
| Cancelar durante a conexão (fechar a aba) | processo `ssh` encerrado em até 252 ms, incluindo ~250 ms de espera do próprio script de clique; nenhum processo restante |
| `cargo build --locked --release` incremental | 31 s |
| `cargo test --locked --release` (34 testes; 1 micro-benchmark ignorado) | 7 s com o alvo compilado; 0,03 s de execução |
| `cargo clippy --locked --all-targets --all-features -D warnings` | 3,4 s incremental, sem avisos |
| Binário release | 65,0 MB (Fase 2: 64,9 MB) |

Leitura: janela pronta e lote PTY dentro da dispersão da referência (com n=10 a mediana do termora ficou 10 ms abaixo); RSS em repouso +2,2 MiB (Fase 2: +1,9 MiB), sem custo de SSH antes da primeira conexão (o broker é criado sob demanda). A conexão pelo app fica igual à do OpenSSH na CLI; o gancho de estado custa cerca de 6 ms por conexão.

## Fase 4 — túneis, SFTP, broadcast, histórico, workspaces, importação

Interface intercalada rodada a rodada com `/usr/bin/cosmic-term` 1.12.0, painel oculto. Mediana [mín.–máx.].

| Caso · ambiente | Janela pronta (ms) | RSS idle (MiB) | CPU idle (%) | Lote PTY (ms) | RSS após lote (MiB) |
|---|---:|---:|---:|---:|---:|
| cosmic-term · Wayland `wgpu` (n=10) | 568 [533–845] | 221,5 [219,9–221,6] | 0,5 [0,0–1,0] | 99 [96–135] | 252,1 |
| termora · Wayland `wgpu` (n=10) | 564 [562–601] | 224,4 [223,9–224,6] | 0,0 [0,0–1,0] | 104 [95–131] | 255,1 |
| cosmic-term · Wayland `tiny-skia` (n=3) | 147 [142–179] | 44,5 | 0,5 | 125 [124–128] | 74,8 |
| termora · Wayland `tiny-skia` (n=3) | 154 [147–171] | 47,3 | 0,0 | 97 [96–128] | 77,6 |
| cosmic-term · Xwayland `wgpu` (n=3) | 572 [551–602] | 182,4 | 0,0 | 96 [96–123] | 213,1 |
| termora · Xwayland `wgpu` (n=3) | 597 [524–600] | 185,5 | 0,0 | 125 [100–152] | 216,1 |

Rede (sshd local, ed25519, 3 execuções dos testes `e2e_`):

| Medida | termora | Referência |
|---|---:|---:|
| Túnel pronto (`-L` respondendo) | 153 ms [153–212] | — |
| Conexão de controle SFTP pronta | 151 ms [151–159] | `sftp` CLI: conexão nova a cada comando |
| Listar diretório | 16 ms [15–16] (uma medição isolada: 149 ms) | `sftp -b` `ls` com conexão nova: 188 ms |
| Download de 50 MB | 140 ms [134–145] (≈340 MiB/s; primeira execução com cache frio: 728 ms) | `sftp` CLI direto, incluindo ~150 ms de conexão: 177 ms |

| Etapa | Duração |
|---|---|
| `cargo build --locked --release` incremental | 41 s |
| `cargo test --locked --release` (50 testes + 4 ignorados) | ≈ 7 s; 0,45 s de execução |
| Testes `e2e_` com sshd local | 0,8 s |
| `cargo clippy -D warnings` | sem avisos |
| Binário | 66,5 MB (Fase 3: 65,0 MB) |

Leitura: janela pronta e lote PTY dentro da dispersão da referência; RSS em repouso +2,9 MiB (Fase 3: +2,2), nada de rede ou SFTP é iniciado antes de uso. Listar pelo SFTP reaproveita a conexão de controle e fica bem abaixo de uma conexão nova. No loopback, o download pela conexão multiplexada é mais lento por byte que o `sftp` direto (o CLI transfere os 50 MB em ~30 ms depois de conectar); em redes reais a banda tende a dominar, mas isso não foi medido.

## Fase 5 — temas próprios

Intercalado, Wayland, painel oculto. Mediana [mín.–máx.].

| Caso | Janela pronta (ms) | RSS idle (MiB) | Lote PTY (ms) |
|---|---:|---:|---:|
| cosmic-term `wgpu` (n=10) | 586 [535–827] | 221,5 | 113 [96–128] |
| termora tema padrão `wgpu` (n=10) | 603 [561–631] | 224,3 | 127 [97–152] |
| termora Graphite `wgpu` (n=10) | 583 [559–612] | 224,4 | 107 [96–137] |
| cosmic-term `tiny-skia` (n=3) | 146 [146–151] | 44,3 | 124 |
| termora tema padrão `tiny-skia` (n=3) | 154 [151–158] | 47,1 | 125 |
| termora Graphite `tiny-skia` (n=3) | 176 [165–176] | 47,2 | 122 |

Construir o tema próprio não altera memória nem saída do PTY; em `tiny-skia` a janela ficou ~20 ms mais lenta (n=3, a confirmar).

## Fase 5 — densidade, tema claro, marcadores de estado

Intercalado, Wayland, painel oculto. Mediana [mín.–máx.].

| Caso | Janela pronta (ms) | RSS idle (MiB) | Lote PTY (ms) |
|---|---:|---:|---:|
| cosmic-term `wgpu` (n=10) | 572 [556–931] | 221,3 | 126 [97–134] |
| termora padrão `wgpu` (n=10) | 600 [565–668] | 224,0 | 125 [101–135] |
| termora Paper + Compacta `wgpu` (n=10) | 590 [569–643] | 224,3 | 110 [98–129] |
| cosmic-term `tiny-skia` (n=5) | 150 [144–154] | 44,4 | 125 [97–152] |
| termora padrão `tiny-skia` (n=5) | 174 [149–177] | 47,2 | 124 [96–135] |
| termora Paper + Compacta `tiny-skia` (n=5) | 174 [162–176] | 47,3 | 126 [103–135] |

Leitura: memória e saída do PTY iguais às fases anteriores. A janela pronta do termora ficou acima da referência nesta rodada (+28 ms em `wgpu`, +24 ms em `tiny-skia`); na rodada anterior da Fase 5 o padrão em `tiny-skia` deu 154 ms e o mínimo agora é 149 ms, então parte é dispersão. A sincronização dos ícones das abas percorre só as abas a cada mensagem e não inicia trabalho em repouso (CPU idle 0–0,5%).

## Fase 6 — pacotes e Flatpak

Intercalado, Wayland. No Flatpak o shell roda no host via `flatpak-spawn`; RSS é do processo da janela. Mediana [mín.–máx.].

| Caso | Janela pronta (ms) | RSS idle (MiB) | Lote PTY (ms) |
|---|---:|---:|---:|
| cosmic-term `wgpu` (n=10) | 593 [560–946] | 221,5 | 124 [88–131] |
| termora nativo `wgpu` (n=10) | 587 [564–623] | 224,5 | 107 [97–130] |
| termora Flatpak `wgpu` (n=10) | 526 [510–548] | 178,4 | 127 [100–130] |
| cosmic-term `tiny-skia` (n=3) | 154 [147–176] | 44,6 | 122 |
| termora nativo `tiny-skia` (n=3) | 172 [149–174] | 47,4 | 124 |
| termora Flatpak `tiny-skia` (n=3) | 279 [276–286] | 47,4 | 130 |

Leitura: com GPU o Flatpak abriu mais rápido e com menos memória (pilha gráfica do runtime 26.08, não código do Termora); com `tiny-skia` o custo fixo do sandbox e do `flatpak-spawn` (~110 ms) aparece. Saída do PTY igual nos três, já que o processo no host escreve direto no terminal. Hooks do OpenSSH no Flatpak (nova instância do sandbox): 123–129 ms cada.

| Pacote | Tamanho | Build (contêiner, builds em paralelo) |
|---|---:|---:|
| tarball de fontes com dependências | 177 MB | ~2,5 min (`just dist`) |
| `.deb` (Debian 13) | 12,5 MB | 12 min |
| `.deb` (Ubuntu 24.04) | 13,6 MB | — |
| `.rpm` (Fedora) | 13,5 MB | 20 min |
| Arch `.pkg.tar.zst` | 17,6 MB | — |
| Flatpak (instalado) | 48,4 MB | 4,8 min (sem cache) |

Os tempos de build de contêiner incluem instalar dependências e o `rustup`, e foram medidos com três builds simultâneos; não servem como referência de CI.

## Redesenho — SFTP inferior, túneis e broadcast

Intercalado, Wayland, painel oculto, catálogo vazio. Máquina em uso por outros programas durante a medição: os tempos absolutos dos dois binários ficaram acima das rodadas anteriores, então só a comparação entre eles vale. O lote PTY usado aqui (40 mil linhas em Python) não é o mesmo programa das rodadas anteriores. Mediana [mín.–máx.].

| Caso | Janela pronta (ms) | RSS idle (MiB) | CPU idle (%) | Lote PTY (ms) |
|---|---:|---:|---:|---:|
| cosmic-term `wgpu` (n=6) | 836 [770–846] | 221,3 | 1,0 [0–2] | 231 [208–270] |
| termora `wgpu` (n=6) | 822 [798–878] | 225,6 | 0,0 [0–2] | 219 [175–245] |
| cosmic-term `tiny-skia` (n=4) | 372 [349–387] | 44,5 | 3,0 [2–22] | 248 [222–286] |
| termora `tiny-skia` (n=4) | 404 [386–407] | 48,4 | 2,0 [1–17] | 247 [228–267] |

Leitura: sem regressão mensurável no lote PTY nem na CPU em repouso. RSS +4 MiB sobre a referência (era +3 MiB na Fase 6). Em `tiny-skia` a janela abre ~30 ms depois, diferença já vista na Fase 5. Todas as 20 rodadas encerraram com código 0 e sem filho restante. A verificação dos destinos de broadcast só percorre as abas quando há seleção; seu custo sob saída intensa não foi medido. Rebuild release incremental 40 s; 85 testes unitários em 0,3 s; 9 testes de ponta a ponta em 1,8 s. Binário: 68,2 MB.

## Redesenho — comandos salvos

Mesmo protocolo e mesma ressalva da seção anterior (máquina em uso; vale a comparação entre os binários), com a ordem alternada a cada rodada. Mediana [mín.–máx.].

| Caso | Janela pronta (ms) | RSS idle (MiB) | CPU idle (%) | Lote PTY (ms) |
|---|---:|---:|---:|---:|
| cosmic-term `wgpu` (n=6) | 826 [786–856] | 221,7 | 0,5 [0–1] | 256 [213–289] |
| termora `wgpu` (n=6) | 835 [794–883] | 226,3 | 0,5 [0–3] | 234 [208–257] |
| cosmic-term `tiny-skia` (n=4) | 391 [356–434] | 44,5 | 3,0 [0–5] | 248 [207–279] |
| termora `tiny-skia` (n=4) | 384 [383–392] | 49,2 | 2,5 [1–4] | 259 [229–268] |

Leitura: diferenças de tempo dentro da dispersão. RSS do termora +0,7–0,8 MiB em relação à etapa anterior; a biblioteca só é lida do banco quando a visão Comandos aparece. Todas as 20 rodadas encerraram com código 0 e sem filho restante. Rebuild release incremental 42 s; 96 testes unitários em 0,3 s; 9 testes de ponta a ponta em 1,8 s. Binário: 69,3 MB.

## Redesenho — histórico de comandos

Medido num display virtual (`Xvfb`, `wgpu` por OpenGL em software), não na sessão gráfica: os valores absolutos não se comparam às seções anteriores, só entre as linhas da tabela. Mesmo programa no PTY, ordem alternada, n=6. Mediana [mín.–máx.].

| Caso | Janela pronta (ms) | RSS idle (MiB) | CPU idle (%) | Lote PTY (ms) |
|---|---:|---:|---:|---:|
| cosmic-term | 572 [534–589] | 233,4 | 0 | 284 [252–303] |
| termora, gravação desligada | 584 [558–880] | 237,9 | 0 | 260 [251–276] |
| termora, gravação ligada e 1.000 registros com 3 destinos | 617 [581–869] | 241,3 | 0 | 262 [247–293] |

Leitura: tempos dentro da dispersão. A diferença de RSS para o COSMIC Terminal continua em ~4,5 MiB; ler 1.000 registros na abertura soma ~3,4 MiB. Todas as 18 rodadas encerraram com código 0 e sem filho restante. Rebuild release incremental 45 s; 103 testes unitários em 0,3 s; 9 testes de ponta a ponta em 1,8 s. Binário: 70,0 MB.

## Consolidação — estabilidade e carga

Display virtual (`Xvfb`, `wgpu` por OpenGL em software), como na seção anterior; ordem alternada, n=6. Mediana [mín.–máx.].

| Caso | Janela pronta (ms) | RSS idle (MiB) | CPU idle (%) | Lote PTY (ms) |
|---|---:|---:|---:|---:|
| cosmic-term | 606 [554–1034] | 233,1 [233–269] | 0 [0–14] | 291 [237–460] |
| termora | 580 [542–596] | 238,0 [238–286] | 0 [0–8] | 283 [270–296] |

Todas as rodadas encerraram com código 0. Diferenças de tempo dentro da dispersão; RSS +4,9 MiB (era ~4,5).

| Carga no app | RSS (MiB) | Descritores | Threads | Filhos |
|---|---:|---:|---:|---|
| 1 aba local | 252,4 | 37 | 56 | 1 shell |
| + 20 abas SSH, ociosas (CPU 0%) | 342,7 | 157 | 76 | 20 `ssh` |
| 20 abas fechadas | 254,4 | 37 | 56 | 1 shell |
| após mais 5 ciclos de abrir e fechar 10 | 255,0 | 37 | 56 | 1 shell |

| Teste prolongado | Resultado |
|---|---|
| 5 min com ~11 GB por um túnel `-L` e `yes` contínuo numa aba SSH | RSS 556,0 → 556,8 MiB, descritores e threads constantes; nenhuma falha atribuída ao túnel (169 pedidos falharam enquanto o servidor HTTP de teste esteve fora do ar; o túnel continuou ativo) |
| 10 quedas de todas as conexões, com reconexão do terminal e dos túneis | 10 de 10; mesmo número de processos e descritores |

As duas tabelas de carga foram medidas antes dos últimos ajustes da etapa (as abas, antes das correções; o teste prolongado, antes do filtro de mensagens dos túneis). Os ~300 MiB a mais com `yes` são o histórico de rolagem de 100 mil linhas do upstream, por aba, liberado ao reconectar ou fechar. Rebuild release incremental 45–74 s; 112 testes unitários em 0,3 s; 9 de ponta a ponta em 1,7 s. Binário: 70,3 MB.

## Configurações, personalização e consistência visual

Display virtual (`Xvfb`, `wgpu` por OpenGL em software), ordem alternada, n=6 por rodada. A máquina estava em uso durante a medição (carga média ~11), então os valores absolutos não se comparam aos da seção anterior; só as linhas da mesma rodada entre si. Mediana [mín.–máx.].

| Rodada | Caso | Janela pronta (ms) | RSS idle (MiB) | CPU idle (%) | Lote PTY (ms) |
|---|---|---:|---:|---:|---:|
| 1 | cosmic-term | 764 [579–881] | 288,4 [233–344] | 13,8 [0–34] | 274 [234–306] |
| 1 | termora | 787 [592–838] | 238,4 [238–344] | 0 [0–42] | 281 [236–322] |
| 2 | cosmic-term | 799 [751–861] | 233,0 [233–344] | 0 [0–30] | 250 [221–306] |
| 2 | termora | 766 [619–884] | 291,2 [238–344] | 13,5 [0–34] | 255 [246–294] |

Leitura: tempos dentro da dispersão, sem regressão visível. RSS e CPU em repouso alternam entre dois patamares nos dois programas; o patamar baixo é o da etapa anterior (233 e 238 MiB). Vale repetir com a máquina livre antes de uma versão estável. Todas as rodadas encerraram com código 0. Rebuild release incremental 45–70 s; 120 testes unitários em 0,3 s; 9 de ponta a ponta em 1,8 s. Binário: 70,4 MB.

O histórico de rolagem agora é configurável; o padrão continua em 100.000 linhas por terminal.

## Homologação 05A — chaveiro e credenciais

Display virtual, ordem alternada, n=6, carga média ~2–3. Mediana [mín.–máx.].

| Caso | Janela pronta (ms) | RSS idle (MiB) | CPU idle (%) | Lote PTY (ms) |
|---|---:|---:|---:|---:|
| cosmic-term | 579 [541–648] | 233,2 [233–261] | 0 [0–10] | 279 [243–305] |
| termora | 323 [309–515] | 240,3 [240–241] | 0 | 283 [250–303] |

O termora rodou no barramento D-Bus isolado da homologação, sem os portais do desktop: a abertura mais rápida vem disso, não de uma melhoria. RSS +2,3 MiB em relação ao patamar anterior, com a mesma ressalva. Lote PTY dentro da dispersão. Rebuild release incremental 45–57 s; 124 testes unitários em 0,3 s; 9 de ponta a ponta em 1,8 s. Binário: 70,3 MB.

## Homologação 05B — SFTP, túneis e rede

Display virtual, barramento isolado, ordem alternada, n=6; máquina em uso (carga média ~3–4). Mediana [mín.–máx.].

| Caso | Janela pronta (ms) | RSS idle (MiB) | CPU idle (%) | Lote PTY (ms) |
|---|---:|---:|---:|---:|
| cosmic-term | 597 [520–671] | 268,2 [233–322] | 11,2 [0–40] | 259 [239–280] |
| termora | 618 [577–709] | 273,8 [239–295] | 12,5 [0–24] | 259 [231–263] |

Leitura: diferenças dentro da dispersão; patamar mínimo de RSS 233 e 239 MiB. RSS e CPU oscilaram nos dois programas por carga externa; a medição controlada fica para a 05C. Rebuild release incremental 45–65 s; 130 testes unitários em 0,3 s; 11 de ponta a ponta em 3,2 s. Binário: 70,4 MB.

## Homologação 05C — Wayland, teclado e carga

Display virtual (`Xvfb`, OpenGL em software), barramento isolado, CachyOS, máquina em uso leve. "04B" é o commit `0d3217d` recompilado na mesma máquina. Ordem alternada, n=10. Mediana [mín.–máx.]. Medido antes do último ajuste da ordem do Tab.

| Caso | Janela pronta (ms) | RSS idle (MiB) | CPU idle (%) | Lote PTY (ms) |
|---|---:|---:|---:|---:|
| cosmic-term | 564 [523–595] | 252,2 [233–278] | 4,0 [0–16] | 281 [247–297] |
| 04B | 587 [541–610] | 238,0 [238–270] | 0 [0–10] | 277 [246–295] |
| 05C | 576 [543–647] | 249,1 [238–271] | 1,5 [0–12] | 267 [252–303] |

Abertura −1,8% e lote −3,5% em relação à 04B, dentro da dispersão. A mediana de RSS alterna entre dois patamares nos três programas; depois de 20 s em repouso, lado a lado, a 04B tem 237,9 MiB e a 05C 238,1 MiB.

| Carga | RSS (MiB) | Descritores | Threads | Observação |
|---|---:|---:|---:|---|
| 1 aba local | 235,2 | 36 | 55 | |
| + 20 SSH ociosas | 304,6 | 157 | 76 | CPU 0% em 20 s |
| Cinco ciclos de abrir e fechar 20 SSH | 240,1 → 241,4 | 37 | 56 | nenhum `ssh` restante |
| 50 terminais locais | 407,6 | 331 | 105 | CPU 0% em 10 s |
| 1.014 sessões salvas | 236,2 | 36 | 55 | busca de 8 letras: 0,9 s de CPU no total |
| Saída contínua, 10 min | 509,1 → 509,7 | 33 | 54 | histórico cheio desde o início; nenhum processo restante |
| Túnel, 10 min, 944 downloads de 200 MB, com 4 envios SFTP simultâneos | 258,9 → 281,7 | 46 → 47 | 59 | inclui o gerenciador de arquivos aberto; nenhum `ssh` nem porta restantes |
| 1.000 comandos no histórico | 248,0 | 44 | 56 | busca de 8 letras: 2,5 s de CPU no total |
| Repouso, 30 min | 238,1 → 238,1 | 33 | 54 | CPU média 0,03% (04B: 0%); medido antes da ordem do Tab |

Histórico de rolagem cheio: 244,6 MiB com 1.000 linhas, 271,1 com 10.000 e 579,3 com 100.000 (padrão). Rebuild release incremental 46–61 s; 133 testes unitários em 0,3 s; 11 de ponta a ponta em 3,0 s. Binário: 70,7 MB.

## Limites e próximos recortes

- Independência confirmada para **janela, shell local e saída/encerramento** fora do desktop COSMIC. Fase 1 adicionou a coexistência de configuração e janela (ver [UPSTREAM](UPSTREAM.md)); diálogos, portais, IME, clipboard, Secret Service e instalação dos ícones ainda não têm smoke específico.
- Dados locais, poucas rodadas e caches de sistema não controlados. A primeira amostra inclui efeitos de inicialização de serviços no bus padrão. Não comparar backends como se fossem GPUs/sessões equivalentes nem inferir vazamento do RSS pós-lote: o scrollback retém dados propositalmente.
- Repetir em Xorg real e em outro hardware; medir latência input-to-present e fluidez de scroll com timestamp de frames; comparar RSS/CPU com múltiplas abas/panes e em ciclos de abertura/fechamento, incluindo processos órfãos. SFTP e seu desempenho só terão baseline de produto após existir uma implementação. Registrar commit, ambiente, backend, carga e dispersão antes de estabelecer metas.

## Log da sessão (Xvfb, 21,5 MB de linhas curtas com `cat`, 5 repetições)

| Situação | Mediana |
|---|---|
| Sem log | 1455 ms |
| Com log | 1505 ms |

O arquivo ficou completo nas cinco repetições. Sem log, o custo por leitura do PTY é a consulta de um indicador atômico.

Importação de 1.000 sessões do Zashterminal (Xvfb): 0,41 s do clique em importar até a gravação completa.

## CPU em repouso com o uso do sistema na barra de status

Xvfb, uma aba local, 60 s por binário, uma rodada, tempo de CPU somado de todas as threads (`schedstat`):

| Binário | Renderização por software (%) | Renderizador padrão (%) |
|---|---:|---:|
| Pacote 1.0.0rc1-1, sem a informação | 0,00 | 0,01 |
| Leitura a cada 3 s, toda mudança redesenha | 2,34 | 0,68 |
| Leitura a cada 5 s, só mudanças de 3 pontos ou mais | 0,99 | 0,01 |

O custo está no redesenho da janela, cerca de 110 ms de CPU por software e 28 ms no renderizador padrão, e não na leitura. O valor varia com a atividade do computador: quanto mais a CPU oscila, mais a barra é atualizada, no máximo uma vez a cada 5 s.

## Desenhar sem a placa de vídeo (2026-12-24)

Opção de Configurações → Avançado, desligada por padrão. Niri em Wayland, RTX 3060, tela cheia em 1920×1080, uma medição de cada. Repouso em 12 s; "saída" é a CPU do Termora em `seq 300000`.

| Modo | Repouso | Saída |
|---|---|---|
| Placa (Vulkan) | 0,00% | 0,77 s |
| Sem a placa | 0,33% | 0,99 s |

Em 1280×860, o RSS foi de 228 MiB com a placa e 54 MiB sem ela.

Fluidez ao mover o ponteiro sobre a barra lateral, 3 s em tela cheia, uma rodada de cada:

| Compilação | Placa (Vulkan) | Sem a placa |
|---|---:|---:|
| `--release` | 45 quadros/s, 19% de CPU | 18 quadros/s, 81% de CPU |
| sem `--release` | 31 quadros/s, 71% de CPU | 0,7 quadro/s, 104% de CPU |

Repouso e saída não mostram esse custo. Por isso a placa vem em uso, inclusive em NVIDIA.

### Abertura de menus

Do soltar do botão ao primeiro quadro do menu, medido por `WAYLAND_DEBUG` em 1280×860 (cinco aberturas na barra de menus e três com o botão direito numa sessão, em ms):

| Compilação | Placa (Vulkan) | Sem a placa |
|---|---:|---:|
| `--release` | 80–91 | 61–138 |
| sem `--release`, antes | 191–263 | mais de 1000 |
| sem `--release`, dependências otimizadas | 89–98 | 119–200 |

Cada menu é uma janela nova. Com a placa e `--release`, cerca de 50 ms são a criação da superfície Vulkan pelo driver, fora do código do Termora. Otimizar também o Termora no perfil `dev` não melhora os menus com a placa de forma perceptível (80–89 ms) e dobra a recompilação, de 37 s para 80 s. A primeira compilação das dependências otimizadas leva cerca de 8 minutos.

## Origem dos campos no editor e cores por tema (2026-12-24)

Niri em Wayland, RTX 3060, `--release`, 1280×860, duas rodadas; repouso em 12 s e CPU do Termora em `seq 300000`.

| Repouso | Saída | RSS |
|---:|---:|---:|
| 0,04% / 0,04% | 0,52 s / 0,59 s | 230 / 230 MiB |

Antes: 0,00%, 0,77 s (em tela cheia) e 228 MiB. O `~/.ssh/config` só é lido ao abrir o editor, fora da interface. Encerramento e tempo até a janela não foram medidos nesta etapa.

## Desenho sem a placa e recuperação da placa (2026-12-28)

Niri em Wayland, RTX 3060, `cargo run` (dependências otimizadas, Termora sem otimização), tela cheia em 1920×1080, uma rodada de 3 s por linha.

| Ação | Sem a placa, antes | Sem a placa, agora | Placa (Vulkan) |
|---|---:|---:|---:|
| Ponteiro nos ícones | 9,0 quadros/s, 88% de CPU | 48,4, 38% | 57,2, 33% |
| Ponteiro nas sessões | 10,3, 94% | 24,8, 42% | 25,2, 20% |
| Rolagem do terminal | 9,9, 84% | 52,3, 104% | 53,0, 94% |
| Digitação | 12,6, 101% | 18,6, 34% | 18,8, 55% |
| Ponteiro num diálogo | 8,6, 88% | 16,6, 18% | 16,2, 16% |
| `seq 200000` (CPU) | 1,40 s | 1,26 s | 1,18 s |

Nas sessões, na digitação e no diálogo, os quadros são limitados pelas mudanças na tela, não pelo desenho. Repouso: 0,00% sem a placa. A imagem é a mesma: diferença máxima de 2 níveis em 255 numa tela cheia de texto. Não medido em placas Intel ou AMD, nem com escala fracionária.

A recuperação depois de perder a placa levou de 275 a 316 ms, com a perda simulada no wgpu; a troca para o desenho sem a placa, cerca de 1 ms.

## Flatpak e ícones embutidos (2026-12-28)

Niri em Wayland, RTX 3060, Flatpak instalado (runtime 26.08), perfil isolado, uma execução.

| Medida | Valor |
|---|---:|
| Compilação do Flatpak (sem cache) | 311 s |
| Arquivo `.flatpak` | 13 MB |
| RSS com a janela aberta | 230 MiB |
| CPU em repouso, 10 s | 0,1 % |
| Pergunta ao host (`flatpak-spawn --host ps`) | 21 ms |

A pergunta ao host ocorre ao fechar abas ou a janela, e no máximo uma vez por segundo com o broadcast aberto. Janela pronta, lote PTY e encerramento não foram medidos de novo.

## Senhas no backup (2026-12-28)

Niri em Wayland, RTX 3060, `--release`, 1280×860, perfil isolado, uma execução.

| Medida | Valor |
|---|---:|
| Executável, sem símbolos | 52,8 → 53,6 MB |
| CPU em repouso, 10 s | 0,00 % |
| RSS com a janela aberta | 229 MiB |
| Exportar com senha, do clique em Salvar ao arquivo gravado | 0,65 s |
| Pico de RSS ao exportar | 538 MiB |

O tempo e o pico vêm da derivação da senha do backup, lenta de propósito (scrypt com 256 MiB), fora da interface; restaurar repete o mesmo custo uma vez. Depois de exportar, o RSS ficou em 283 MiB, já contando o seletor de arquivos. Janela pronta, lote PTY e encerramento não foram medidos de novo.

## Pacotes da 1.0.0 (2026-12-29)

Uma execução por linha, janela recém-aberta. As duas primeiras são da candidata `1.0.0rc1-2`, em niri com RTX 3060; as outras, da 1.0.0 em contêiner, X11 e sem placa de vídeo.

| Caso | RSS | CPU em repouso, 8 s |
|---|---:|---:|
| Arch | 230 MiB | 0,1 % |
| Flatpak | 233 MiB | 0,0 % |
| `.deb`, `.rpm` e portátil, opção da placa ligada (OpenGL por software) | 205–215 MiB | não medida |
| Os mesmos, opção desligada | 45–48 MiB | não medida |

Janela pronta, lote PTY e tempo de encerramento não foram medidos de novo.

## Gerenciador local e pacote da 1.1.0 (2026-12-31)

Pacotes Arch da 1.0.0 e da 1.1.0 no niri (Wayland, RTX 3060), perfil vazio, 5 execuções alternadas depois de uma de aquecimento. Mediana (mínimo a máximo).

| Medida | 1.0.0 | 1.1.0 |
|---|---:|---:|
| Janela pronta | 556 ms (535–625) | 585 ms (544–615) |
| RSS em repouso | 237 MiB | 237 MiB |
| CPU em repouso, 8 s | 0,0 % | 0,1 % |
| Lote PTY, 400 mil linhas | 1295 ms (1271–1341) | 1288 ms (1233–1297) |
| Encerramento | 157 ms (146–314) | 162 ms (146–173) |

As faixas se sobrepõem: sem diferença além da variação entre execuções. O gerenciador de arquivos ficou fechado. Acompanhar o `cd` usa a leitura de pasta que já existia para o nome da aba.
