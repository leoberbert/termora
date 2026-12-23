# Desenvolvimento

## Linux

O manifesto pede Rust **1.93+**, edição 2024; use o `Cargo.lock` do projeto. `libcosmic`, seu submódulo Iced e `cosmic-files` vêm de Git; um cache frio exige acesso aos repositórios e ao registry. Se o transporte Git embutido falhar, use `CARGO_NET_GIT_FETCH_WITH_CLI=true`, sem mudar as revisões.

A [CI original](../.github/workflows/rust-checks.yml) instala `pkg-config`, `libxkbcommon-dev`, `libfontconfig1-dev`, `libfreetype6-dev`, `libglvnd-dev`, `libinput-dev`, `libvulkan-dev`, `libwayland-dev`, `libx11-dev`, `libxcursor-dev`, `libxi-dev`, `libxrandr-dev`, `libasound2-dev` e `libdbus-1-dev` no Ubuntu. Use equivalentes da distribuição; essa é a lista da CI, não uma lista mínima comprovada. Em runtime, teste fontes monoespaçadas, locale/IME, compositor/servidor e driver de vídeo. D-Bus, Secret Service e portais devem ser avaliados por funcionalidade, não tratados como exigência para abrir um shell. `just` é útil para instalação e empacotamento oficiais, não para `cargo build`.

```sh
cargo build --locked --release
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
```

Use `cargo test --locked <filtro>` no desenvolvimento para casos diretamente afetados. Para checar o produto futuro, mantenha os dois backends de janela em jobs separados, fixtures sintéticas e servidores locais de teste para SSH/SFTP. A CI herdada de upstream tem filtros de branch `master`; adaptar os gatilhos do produto na fase de distribuição/CI. Valide dependências Rust e bibliotecas de sistema contra avisos antes de releases; não trate Clippy como auditoria de dependências.

## Medição obrigatória ao fim de cada etapa

Cada etapa termina com tempos medidos: duração de `cargo build --locked --release` e de `cargo test`, mais o protocolo de [desempenho](PERFORMANCE.md) (janela pronta, RSS e CPU em repouso, lote PTY e encerramento limpo), nos mesmos ambiente e renderers da baseline. Registre medianas e intervalos em `docs/PERFORMANCE.md` e compare com a baseline; testes novos devem ser rápidos e determinísticos.

## Testes de SSH de ponta a ponta

Não usar `~/.ssh`, o keyring pessoal nem servidores reais. O teste da Fase 3 usou: `sshd` sem privilégios em `127.0.0.1:22222` com chaves geradas em diretório temporário; um `ssh` de teste no início do `PATH` que só executa `/usr/bin/ssh -F <config temporária>` (known_hosts, identidades e `IdentityAgent none` isolados); `dbus-daemon` privado com `gnome-keyring-daemon --unlock` e `XDG_*_HOME` temporários; a interface em Xwayland, acionada com XTEST e capturada com `niri msg action screenshot-window`. Autenticação por senha não foi testada de ponta a ponta porque o `sshd` sem root não valida senhas; o mesmo caminho de askpass foi exercido com passphrase de chave.

### Túneis e SFTP

`cargo test --release e2e_ -- --ignored --test-threads=1` com `TERMORA_E2E_DIR` apontando para a mesma estrutura descrita em `src/connections/e2e_tests.rs` (sshd sem root em 127.0.0.1:22222, wrapper de `ssh`, servidor HTTP em 127.0.0.1:18080 servindo `$TERMORA_E2E_DIR/remote`). Sem a variável os testes não fazem nada. Cobrem `-L`/`-D`/`-R` com confirmação de prontidão, porta local ocupada, `-R` recusado, login recusado, host key desconhecida, jump host (prontidão do destino e encerramento da cadeia), IPv6 em `::1`, encaminhamentos herdados encontrados por `ssh -G` e SFTP. O teste do SFTP altera `remote/`; recrie o arquivo `a b*c.txt` antes de rodar de novo.

Automação da interface por XTEST só num display virtual (`Xvfb`, com `ICED_BACKEND=wgpu WGPU_BACKEND=gl LIBGL_ALWAYS_SOFTWARE=1`): na sessão gráfica do usuário o foco muda e as teclas simuladas ou as dele vão para a janela errada.

## Pacotes

Ver [empacotamento](PACKAGING.md): `just dist` e os scripts em `packaging/ci/` (rodam em contêineres Docker).

## Rodar o original

`cargo run --locked --release -- --no-daemon` abre o Termora (app-id `io.github.leoberbert.Termora`). Para comparar com o original, use uma árvore de trabalho no commit da [baseline](UPSTREAM.md), diretórios XDG vazios e bus de sessão separado; não faça `just install` na instalação do usuário. Para testar coexistência, inicie os dois binários juntos com o mesmo `XDG_CONFIG_HOME` vazio: cada um deve ler e escrever somente em `cosmic/<seu app-id>/`.
