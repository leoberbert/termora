# Termora — nome provisório

Fundação de um terminal profissional independente para Linux, derivado do COSMIC Terminal. A versão atual tem identidade, configuração e pacote próprios e pode coexistir com o COSMIC Terminal, mas ainda não tem catálogo de sessões remotas.

- [Roadmap](ROADMAP.md) e [matriz de funcionalidades](docs/FEATURE_MATRIX.md)
- [Arquitetura](docs/ARCHITECTURE.md) e [plano do gerenciador de sessões](docs/SESSIONS.md)
- [Compilar e testar](docs/DEVELOPMENT.md) e [baseline original](docs/PERFORMANCE.md)
- [Segurança](docs/SECURITY.md), [direção visual](docs/DESIGN_SYSTEM.md) e [mudanças](CHANGELOG.md)
- [Histórico e atribuições](docs/UPSTREAM.md) e [licença GPL-3.0-only](LICENSE)

## COSMIC Terminal (base original)

COSMIC terminal emulator, built using [alacritty\_terminal](https://docs.rs/alacritty_terminal) that is provided by the [alacritty](https://github.com/alacritty/alacritty) project. `cosmic-term` provides bidirectional rendering and ligatures with a custom renderer based on [cosmic-text](https://github.com/pop-os/cosmic-text).

The `wgpu` feature, enabled by default, supports GPU rendering using `glyphon`
and `wgpu`. If `wgpu` is not enabled or fails to initialize, then rendering falls
back to using `softbuffer` and `tiny-skia`.

## Color Schemes

Custom color schemes can be imported from the `View -> Color schemes...` menu item.
You can find templates for color schemes in the [color-schemes](color-schemes) folder.
