# ADR 0007 — Cópia de cinco crates do Iced: recuperação da placa de vídeo e desenho sem ela

**Estado:** aceito e implementado, por decisão explícita do mantenedor. Provisório: sai quando houver correção equivalente na libcosmic.

## Problema

Quando o driver perde o dispositivo gráfico, o wgpu avisa por uma chamada que o Iced não registra, e o primeiro recurso criado depois disso derruba o processo. Num terminal isso fecha todas as sessões. Foi visto em uso normal, com NVIDIA e Wayland.

O tratamento só cabe no laço do `iced_winit`, dono do compositor, das superfícies e dos renderizadores. Não há ponto de extensão para fazê-lo no Termora.

## Decisão

`crates/iced/` traz `iced_graphics`, `iced_renderer`, `iced_tiny_skia`, `iced_wgpu` e `iced_winit` como estão na libcosmic do `Cargo.lock`, ligados por `[patch]`. O restante do Iced e a libcosmic continuam vindo do upstream.

- O compositor registra a perda e os erros do wgpu, em vez de deixar que derrubem o processo.
- O laço confere a perda a cada evento e recria dispositivo, superfícies e renderizadores de todas as janelas. Terminais, conexões e estado da interface não são tocados.
- Outra perda em menos de 30 s, ou falha ao recriar, passa para o desenho sem a placa até o aplicativo ser reaberto.
- A instância e o adaptador são mantidos. Recriar também a instância derrubou o driver da NVIDIA (620.85.02) na superfície seguinte.
- A imagem do quadro interrompido é devolvida antes de descartar a superfície, e o redesenho é pedido direto ao laço: o do winit espera um quadro que nunca foi entregue.

O desenho sem a placa, usado também em máquinas sem driver de vídeo, ficava em 9 quadros por segundo. Três causas, corrigidas em `iced_tiny_skia` e `iced_graphics`:

- Glifos sem imagem, como o espaço, não entravam no cache e eram refeitos a partir da fonte a cada quadro.
- Textos `Raw`, como o do terminal, nunca eram iguais ao do quadro anterior, e qualquer mudança redesenhava o terminal inteiro. A comparação é pelo ponteiro: com uma referência fraca viva, o buffer não pode ser alterado no lugar.
- Retângulos lisos e glifos passavam pelo rasterizador de caminhos. Quando alinhados aos pixels, são escritos direto; cantos arredondados continuam suavizados.

## Alternativas

- Fork da libcosmic e do Iced em repositórios próprios: dois repositórios e um submódulo a manter para o mesmo ajuste.
- Desenhar sem a placa em NVIDIA: evita a queda, mas a interface ficou lenta demais (ver [medições](../PERFORMANCE.md)).
- Esperar o upstream: o [iced#3602](https://github.com/iced-rs/iced/pull/3602) tem a mesma ideia, mas está aberto, precisa chegar ao Iced da libcosmic e recria a instância.

## Custo

Ao atualizar a libcosmic, copiar de novo os cinco crates da nova revisão e reaplicar os ajustes; ver [upstream](../UPSTREAM.md). O `[patch]` não é aplicado se a versão do Iced mudar, e o Cargo avisa que ele ficou sem uso.
