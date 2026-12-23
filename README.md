# Termora

Terminal para Linux voltado a quem trabalha com muitos servidores: sessões SSH em pastas, gerenciador de arquivos SFTP por aba, túneis, broadcast com revisão e senhas só no chaveiro do sistema. Usa o OpenSSH instalado e importa sessões do OpenSSH, Zashterminal e SecureCRT. Deriva do COSMIC Terminal e pode conviver com ele.

Versão atual: 1.0.0-rc.1, candidata à 1.0. Pacotes: [Arch/CachyOS e Flatpak](docs/PACKAGING.md).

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
