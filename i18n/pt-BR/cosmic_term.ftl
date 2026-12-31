cosmic-terminal = Terminal
comment = Emulador de terminal do ambiente COSMIC
app-name = Termora
app-description = Terminal com sessões SSH, SFTP, túneis e broadcast
menu-about-app = Sobre o Termora…
keywords = Comando;Shell;Terminal;Console;CLI;SSH;SFTP;
new-terminal = Novo terminal

# Context Pages


## About

repository = Repositório
support = Suporte
about-changes = Novidades
about-author = Autor no GitHub
about-upstream = Baseado no COSMIC Terminal

## Color schemes

color-schemes = Esquemas de cores
rename = Renomear
export = Exportar
delete = Excluir
import = Importar
import-errors = Erros de Importação

## Profiles

profiles = Perfis
name = Nome
command-line = Linha de comando
tab-title = Título da aba
tab-title-description = Sobrescrever o título da aba padrão
add-profile = Adicionar perfil
new-profile = Novo perfil
make-default = Tornar padrão
working-directory = Diretório de trabalho
hold = Manter
remain-open = Continuar aberto depois que o processo secundário terminar.

## Settings

settings = Configurações

### Appearance

theme = Tema
match-desktop = Estilo do sistema
dark = Estilo escuro
light = Estilo claro
syntax-dark = Esquema de cores escuro
syntax-light = Esquema de cores claro
default-zoom-step = Incremento de zoom
transparency = Transparência do fundo
transparency-description = Mostra o que está atrás da janela no fundo do terminal. Em 0%, o fundo é sólido. O texto não muda.
blur = Desfocar o fundo
blur-description = Borra o que aparece atrás da janela. Dá para notar melhor a partir de 40% de transparência. A intensidade é definida pelo ambiente gráfico.
blur-unsupported = O seu ambiente gráfico não oferece desfoque para as janelas.

### Font

font = Fonte
advanced-font-settings = Configurações avançadas de fonte
default-font = Fonte
default-font-size = Tamanho da fonte
default-font-stretch = Esticamento da fonte
default-font-weight = Peso padrão da fonte
default-dim-font-weight = Peso da fonte fraca
default-bold-font-weight = Peso da fonte em negrito
use-bright-bold = Usar negrito brilhante

### Splits

splits = Divisões
focus-follow-mouse = Foco de digitação segue o mouse

### Advanced

show-headerbar = Mostrar cabeçalho
hide-headerbar = Ocultar cabeçalho
show-header-description = Quando oculto, mostre-o de novo pelo menu do botão direito.
# Find
find-placeholder = Localizar...
find-previous = Localizar o anterior
find-next = Localizar o próximo

# Menu


## File

file = Arquivo
new-tab = Nova aba
new-window = Nova janela
profile = Perfil
menu-profiles = Gerenciar perfis…
show-sessions = Mostrar painel de sessões
hide-sessions = Ocultar painel de sessões
show-broadcast = Mostrar Broadcast SSH
hide-broadcast = Ocultar Broadcast SSH
duplicate-tab = Duplicar aba
rename-tab = Renomear aba…
rename-tab-title = Renomear aba
rename-tab-name = Nome da aba
rename-tab-hint = Deixe em branco para usar o título automático.
close-tab = Fechar aba
quit = Encerrar

## Edit

edit = Editar
copy = Copiar
paste = Colar
select-all = Selecionar tudo
find = Localizar
clear-scrollback = Limpar histórico de rolagem

## View

view = Exibir
zoom-in = Aumentar texto
zoom-reset = Redefinir zoom
zoom-out = Diminuir texto
next-tab = Próxima aba
previous-tab = Aba anterior
split-horizontal = Dividir horizontalmente
split-vertical = Dividir verticalmente
pane-toggle-maximize = Maximizar/restaurar divisão
menu-color-schemes = Esquemas de cores...
menu-settings = Configurações...
menu-about = Sobre o Terminal...
open-link = Abrir link
menu-password-manager = Senhas...
passwords-title = Senhas
add-password = Adicionar senha
password-input = Senha
password-input-description = Descrição
add-another-keybinding = Adicionar outra combinação de teclas
cancel = Cancelar
close-window = Fechar janela
copy-or-sigint = Copiar ou SIGINT
disable = Desabilitar
focus-pane-down = Focar o quadro abaixo
focus-pane-left = Focar o quadro à esquerda
focus-pane-right = Focar o quadro à direita
focus-pane-up = Focar o quadro acima
menu-keyboard-shortcuts = Atalhos de teclado...
no-shortcuts = Sem atalhos
password-manager = Gerenciador de senhas
paste-primary = Colar primário
replace = Substituir
reset-to-default = Restaurar padrão
shortcut-capture-hint = Pressione a combinação de teclas. Esc cancela.
shortcut-group-clipboard = Área de transferência
shortcut-group-other = Outro
shortcut-group-tabs = Abas
shortcut-group-window = Janela
shortcut-group-zoom = Zoom
shortcut-replace-body = { $binding } já está atribuído a { $existing }. Substituir por { $new_action }?
shortcut-replace-title = Substituir atalho?
tab-activate = Ativar aba { $number }
toggle-fullscreen = Alternar para tela cheia
copy-link = Copiar link
tab-new-inherit-working-directory = Novas abas herdam o diretório
tab-new-inherit-working-directory-description = Abre novos terminais locais no diretório do terminal ativo.
show-pane-borders = Mostrar bordas das divisões
move-tab-left = Mover para a esquerda
move-tab-right = Mover para a direita

## Sessions
save = Salvar
focus-panel = Alternar o foco do teclado entre terminal e painel
row-actions = Ações
toggle-sessions = Mostrar/ocultar painel de sessões
toggle-sidebar = Mostrar/ocultar barra lateral
hide-sidebar = Ocultar barra lateral
show-sidebar = Mostrar barra lateral
sessions-title = Sessões
sessions-create-session = Nova sessão
sessions-create-folder = Nova pasta
sessions-new-session = + Sessão
sessions-new-folder = + Pasta
sessions-search = Buscar sessões…
sessions-loading = Carregando…
sessions-empty = Nenhuma sessão ainda. Use “+ Sessão” para criar uma.
sessions-no-match = Nenhuma sessão encontrada.
sessions-favorites = FAVORITOS
sessions-recent = RECENTES
sessions-all = TODAS AS SESSÕES
sessions-open = Abrir em nova aba
sessions-open-all = Abrir todas em abas
sessions-edit = Editar…
sessions-edit-session = Editar sessão
sessions-edit-folder = Editar pasta
sessions-duplicate = Duplicar
sessions-delete = Excluir
sessions-favorite = Favorita
sessions-unfavorite = Remover dos favoritos
sessions-name = Nome
sessions-description = Descrição
sessions-directory = Diretório de trabalho
sessions-folder = Pasta
sessions-top-level = (Nível superior)
sessions-delete-session-body = Excluir a sessão “{ $name }”? Isso não pode ser desfeito.
sessions-delete-folder-body = Excluir a pasta “{ $name }” e { $count ->
    [one] a sua { $count } sessão
   *[other] as suas { $count } sessões
}? Isso não pode ser desfeito.
sessions-protocol = Tipo de conexão
sessions-auth = Autenticação
sessions-auth-auto = Automática (agente, chaves, senha)
sessions-auth-key = Somente chave pública
sessions-auth-password = Somente senha
sessions-keepalive = Intervalo de keepalive, segundos (opcional)
sessions-timeout = Tempo limite de conexão, segundos (opcional)
sessions-secret-unavailable = Armazenamento seguro indisponível nesta build
sessions-secret-invalid = O segredo não pode conter quebras de linha
sessions-number-invalid = { $field }: informe um número inteiro
ssh-reconnect = Reconectar
toggle-broadcast = Broadcast para terminais SSH
tunnels-title = Túneis SSH
tunnels-stopped = Parado
tunnels-starting = Iniciando…
tunnels-running = Ativo
tunnels-stopping = Parando…
tunnels-lost = Conexão perdida
tunnels-lost-summary = A conexão dos túneis foi encerrada inesperadamente.
tunnels-failed = Falhou
tunnels-ended = A conexão dos túneis terminou
tunnels-exit-error = o ssh terminou com erro
tunnels-summary-changing = { $count } em transição
tunnels-reconnect = Reconectar
tunnels-unmanaged = A configuração do OpenSSH contém encaminhamentos ou opções não gerenciados pelo Termora. Revise a configuração SSH antes de iniciar estes túneis.
tunnels-start-timeout = Os encaminhamentos não foram confirmados a tempo. O processo SSH foi encerrado.
tunnel-side-local = escuta aqui
tunnel-side-remote = no servidor
tunnels-exposed-short = Exposto à rede
tunnels-tree-marker = { $count ->
        [one] Túneis ativos: { $count } encaminhamento
       *[other] Túneis ativos: { $count } encaminhamentos
    }
tunnels-socks-exposed = Este proxy pode ficar acessível a outros dispositivos da rede, sem autenticação própria.
tunnels-remote-requested = Endereço de escuta solicitado: { $address }. A exposição efetiva depende da configuração do servidor SSH.
tunnels-form-back = Voltar à lista
tunnels-start = Iniciar túneis
tunnels-stop = Parar túneis
tunnels-cancel = Cancelar início
tunnels-retry = Tentar novamente
tunnels-manage = Gerenciar túneis
tunnels-edit = Editar túneis
tunnels-copy-config = Copiar configuração
tunnels-details = Detalhes técnicos
tunnels-details-hide = Ocultar detalhes técnicos
tunnels-copy-details = Copiar detalhes
tunnels-add = Adicionar túnel
tunnels-search = Buscar túneis…
tunnels-summary = { $running } { $running ->
        [0] ativos
        [one] ativo
       *[other] ativos
    } · { $stopped } { $stopped ->
        [0] parados
        [one] parado
       *[other] parados
    } · { $failed } com falha
tunnels-count = { $count ->
        [one] { $count } encaminhamento
       *[other] { $count } encaminhamentos
    }
tunnels-empty-title = Nenhum túnel configurado
tunnels-empty-body = Configure encaminhamentos SSH para acessar serviços locais ou remotos com segurança.
tunnels-no-match-title = Nenhum túnel encontrado
tunnels-no-match-body = Tente buscar por outra sessão, endereço ou porta.
tunnels-clear-search = Limpar busca
tunnels-pick-session = Escolha a sessão SSH que receberá o túnel:
tunnels-exposed-warning = Este encaminhamento pode ficar acessível a outros dispositivos da rede.
tunnels-socks-open = Outros dispositivos poderão utilizar o proxy sem autenticação própria.
tunnels-exposed-title = Iniciar túneis expostos à rede?
tunnels-exposed-risk = Estes encaminhamentos não escutam só no loopback: outros dispositivos da rede poderão se conectar a eles enquanto estiverem ativos.
tunnels-remote-unverified = Encaminhamentos remotos: o servidor SSH decide onde escutam. Com GatewayPorts habilitado, até um pedido em loopback pode ficar acessível pela rede do servidor, e isso não pode ser verificado daqui.
tunnels-delete-running = Os túneis SSH ativos desta sessão serão parados.
tunnels-edit-running = Os túneis desta sessão estão ativos. Pare-os antes de alterar a configuração.
tunnels-stop-and-save = Parar túneis e salvar
tunnels-forwardings = Encaminhamentos de portas
tunnels-forwardings-help = Configure os túneis associados a esta sessão.
tunnels-none = Nenhum túnel configurado.
tunnels-group-note = Os encaminhamentos desta sessão são iniciados e interrompidos em conjunto.
tunnels-edit-one = Editar túnel
tunnels-remove-one = Remover da configuração
tunnels-legacy = A configuração salva não pôde ser lida pelo editor e será mantida como está: { $text }
tunnels-legacy-discard = Descartar e configurar de novo
tunnels-form-add = Adicionar túnel SSH
tunnels-form-edit = Editar túnel SSH
tunnels-form-apply = Aplicar
tunnels-form-kind = Tipo de encaminhamento
tunnels-form-address = Endereço de escuta
tunnels-form-host = Host de destino
tunnels-form-saved-as = Configuração gerada
tunnels-loopback-local = Escuta restrita ao seu computador.
tunnels-gateway-ports = A exposição efetiva depende da política GatewayPorts do servidor.
tunnels-socks-no-auth = O proxy SOCKS não possui autenticação própria.
history-title = Histórico
history-empty = Nenhuma conexão registrada ainda.
history-clear = Limpar histórico
history-closed = Encerrada
history-failed = Falhou
history-lost = Conexão perdida
history-cancelled = Cancelada
workspaces-title = Workspaces
workspaces-help = Um workspace reabre, na ordem, as sessões salvas abertas agora em abas. Divisões e abas locais que não são sessões não são salvas.
workspaces-name = Nome do workspace
workspaces-save = Salvar abas abertas
workspaces-open = Abrir
workspaces-item = { $name } ({ $count })
data-title = Importar / exportar
data-exported = Salvo em { $path }
sftp-terminal = Terminal SFTP
sftp-open = Arquivos SFTP
sftp-connecting = Conectando…
sftp-connection-closed = A conexão SFTP foi encerrada. Abra a sessão no terminal uma vez para aceitar a chave do host ou digitar a senha, ou guarde a senha na sessão.
sftp-mkdir = Nova pasta
sftp-upload = Enviar…
sftp-hidden = Mostrar ocultos
sftp-download = Baixar
sftp-rename = Renomear
sftp-chmod = Permissões
sftp-rename-label = Novo nome para “{ $name }”
sftp-mkdir-label = Nome da pasta
sftp-chmod-label = Modo de “{ $name }” (atual { $mode }), ex.: 644
sftp-invalid-name = Informe um nome sem “/”
sftp-invalid-mode = Informe um modo octal como 644 ou 0755
sftp-queued = Na fila
sftp-uploading = Enviando… { $size }
sftp-done = Concluído
sftp-cancelled = Transferência cancelada.
sftp-clear = Limpar concluídos
broadcast-title = Broadcast
broadcast-connected = { $count ->
    [0] 0 disponíveis
    [one] { $count } disponível
   *[other] { $count } disponíveis
}
broadcast-selected = { $count ->
    [0] 0 selecionados
    [one] { $count } selecionado
   *[other] { $count } selecionados
}
broadcast-search = Buscar terminais...
broadcast-no-match = Nenhum terminal encontrado
broadcast-section-ssh = TERMINAIS SSH
broadcast-section-local = TERMINAIS LOCAIS
broadcast-section-unavailable = INDISPONÍVEIS
broadcast-target-details = { $address } · painel { $pane }, aba { $tab }
broadcast-empty-title = Nenhum terminal disponível
broadcast-empty-body = Abra terminais em abas ou painéis e escolha aqui quais recebem o comando.
broadcast-select-others = Marcar SSH sem PROD
broadcast-select-others-short = SSH sem PROD
broadcast-select-others-tooltip = Marca os terminais SSH conectados sem a tag PROD. Os locais são marcados um a um. A falta da tag não garante que o ambiente seja seguro.
broadcast-clear = Limpar
broadcast-history = Histórico de envios
broadcast-history-short = Histórico
broadcast-hide = Ocultar painel (mantém rascunho e destinos)
broadcast-no-targets = Nenhum destino selecionado. Marque os terminais na barra lateral para enviar um comando.
broadcast-targets = { $count ->
    [one] { $count } terminal selecionado
   *[other] { $count } terminais selecionados
}
broadcast-production-count = { $count } PROD
broadcast-local-count = { $count ->
    [one] { $count } local
   *[other] { $count } locais
}
broadcast-busy = Há um programa em execução: é ele que vai receber o comando
broadcast-busy-title = Enviar com um programa em execução?
broadcast-mixed-title = Enviar também para este computador?
broadcast-mixed-warning = Há terminais locais entre os destinos: o comando também será executado neste computador.
broadcast-placeholder = Digite um comando...
broadcast-hint = Ctrl+Enter para enviar
broadcast-send-none = Enviar comando
broadcast-send = { $count ->
    [one] Enviar para { $count } terminal
   *[other] Enviar para { $count } terminais
}
broadcast-removed = Fora dos destinos, sessão encerrada: { $names }
broadcast-review-cancelled = Envio cancelado, sessão encerrada: { $names }. Nada foi enviado.
broadcast-review-changed = Envio cancelado: os destinos mudaram durante a revisão. Nada foi enviado.
broadcast-last = ÚLTIMO ENVIO
broadcast-total-queued = { $count ->
    [0] 0 enfileirados
    [one] { $count } enfileirado
   *[other] { $count } enfileirados
}
broadcast-total-failed = { $count ->
    [one] { $count } falha
   *[other] { $count } falhas
}
broadcast-total-skipped = { $count ->
    [one] { $count } ignorado
   *[other] { $count } ignorados
}
broadcast-queued = Enfileirado
broadcast-failed = Falha no envio
broadcast-skipped = Ignorado
broadcast-confirm-title = Enviar comando para produção?
broadcast-confirm-body = O comando será enviado para { $count ->
    [one] { $count } terminal, de produção.
   *[other] { $count } terminais, incluindo { $production } de produção.
}
broadcast-confirm-targets = DESTINOS
broadcast-confirm-note = Revise o comando e certifique-se de que todos os terminais estão no contexto correto.
broadcast-confirm = Confirmar envio
broadcast-ssh-title = Enviar comando para servidores SSH?
broadcast-remember = Lembrar minha decisão para estes terminais
broadcast-remember-tooltip = Vale até fechar o Termora. Produção, reconexões e outros terminais continuam pedindo confirmação.
broadcast-remembered = Envio sem confirmação.
broadcast-ask-again = Voltar a perguntar
broadcast-context = Verifique se os terminais selecionados estão prontos para receber comandos.
broadcast-context-short = Terminais prontos? · Ctrl+Enter envia
broadcast-locate = Localizar terminal
broadcast-production-tag = Marcado como produção
broadcast-review = Revisar destinos
broadcast-review-title = Os destinos mudaram. Enviar mesmo assim?
broadcast-review-body = O comando será enviado para { $count ->
    [one] { $count } terminal.
   *[other] { $count } terminais.
}
density = Densidade da interface
density-description = Espaçamento de painéis, listas e diálogos. A grade do terminal não muda.
density-compact = Compacta
density-standard = Padrão
density-spacious = Espaçosa
sessions-production-marker = produção
ssh-invalid-host = O host deve ser um nome, endereço IP ou alias do ssh_config, sem espaços
ssh-invalid-user = O usuário não pode começar com "-" nem conter espaços
ssh-invalid-port = A porta deve estar entre 1 e 65535
ssh-invalid-identity = O caminho do arquivo de chave é inválido
tunnel-invalid-port = "{ $value }" não é uma porta (1-65535)
tunnel-invalid-fields = "{ $spec }" tem número errado de campos
tunnel-invalid-host = "{ $host }" não é um host de destino válido
tunnel-duplicate-port = A porta { $port } é usada por dois túneis
tunnel-invalid-address = "{ $address }" não é um endereço válido
tunnel-kind-local = Local (-L)
tunnel-kind-remote = Remoto (-R)
tunnel-kind-dynamic = Dinâmico (-D)
tunnel-listen-local = Escuta no seu computador
tunnel-listen-remote = Escuta no servidor SSH
tunnel-target-via-server = Destino acessado pelo servidor SSH
tunnel-target-via-local = Destino acessado pelo seu computador
tunnel-socks = Proxy SOCKS4/5
tunnel-explain-local = Acesse um serviço remoto através de uma porta no seu computador.
tunnel-explain-remote = Disponibilize um serviço local através de uma porta no servidor SSH.
tunnel-explain-dynamic = Utilize o servidor SSH como proxy SOCKS4/5.
tunnel-error-port-busy = Porta local ocupada.
tunnel-error-port-busy-at = Porta local ocupada: { $address } já está em uso.
tunnel-error-remote = Não foi possível estabelecer o encaminhamento remoto.
tunnel-error-auth = Falha de autenticação SSH.
tunnel-error-refused = Conexão recusada pelo servidor.
tunnel-error-timeout = Tempo limite de conexão excedido.
tunnel-error-resolve = Não foi possível localizar o servidor.
tunnel-error-host-key = Não foi possível verificar a identidade do servidor.
tunnel-error-unknown = Não foi possível iniciar os túneis SSH.
status-tunnels = { $count ->
        [one] { $count } túnel ativo
       *[other] { $count } túneis ativos
    }
status-tunnels-groups = { $count } túneis · { $groups } sessões
status-tunnels-tooltip = Encaminhamentos SSH confirmados como ativos. Clique para gerenciar.
exit-tunnels-title = Encerrar o Termora?
exit-tunnels-body = Há túneis SSH em execução. Ao sair, todos os encaminhamentos serão encerrados.
exit-tunnels-confirm = Sair mesmo assim
ssh-invalid-jump = Jump host inválido "{ $hop }": use [usuário@]host[:porta], separados por vírgula
ssh-invalid-seconds = Keepalive e tempo limite devem estar entre 1 e { $max } segundos
sftp-up = Pasta acima
sftp-refresh = Atualizar
files-title = Arquivos
files-empty = Clique em Arquivos para ver os arquivos do terminal ativo. Numa aba SSH, conecte-se antes.
files-local = Arquivos locais
files-this-computer = Este computador
files-open = Abrir
files-copy-path = Copiar caminho
files-terminal-folder = Ir para a pasta do terminal
files-terminal-unknown = Não foi possível descobrir a pasta do terminal.
files-hide = Ocultar painel
files-close = Fechar arquivos
files-docked-local = Os arquivos deste computador estão abertos no gerenciador de arquivos (Ctrl+Shift+E mostra ou oculta).
files-delete-file-title = Excluir arquivo?
files-delete-dir-title = Excluir pasta?
files-delete-file-note = O arquivo será excluído permanentemente deste computador, sem passar pela lixeira.
files-delete-dir-note = A pasta será excluída deste computador; só pastas vazias podem ser excluídas.
sessions-new-session-tooltip = Nova sessão
sessions-new-folder-tooltip = Nova pasta
sessions-production-badge = PROD
sessions-connected-marker = Conectada
activity-settings = Configurações
sessions-production-badge-short = P
status-connected = Conectado
status-connecting = Conectando…
status-unverified = Em execução (estado não observável)
status-failed = Falha na conexão
status-lost = Conexão perdida
status-closed = Desconectado
status-local = Terminal local
status-this-computer = Este computador
status-cpu = CPU: { $value }%
status-memory = Memória: { $value }%
status-disk = Disco: { $value }%
status-connected-in = Conectado em { $ms } ms
status-broadcast = { $count ->
    [one] Broadcast · { $count } destino
   *[other] Broadcast · { $count } destinos
}
status-broadcast-tooltip = Terminais selecionados para broadcast. Clique para abrir o painel.
editor-general = Geral
editor-server = Servidor SSH
editor-auth-method = Método
editor-connection = Conexão
editor-tunnels = Túneis SSH
editor-port = Porta
editor-browse = Procurar…
editor-discard-question = Descartar alterações não salvas?
editor-discard = Descartar
editor-keep-editing = Continuar editando
editor-organization = Organização
editor-protocol-local = Terminal local
editor-protocol-ssh = SSH
editor-host = Host
editor-user = Usuário
editor-command = Comando
editor-identity-file = Chave privada
editor-jump = Servidores intermediários (jump hosts)
editor-keepalive = Keepalive (s)
editor-timeout = Timeout de conexão (s)
editor-tags = Tags
editor-favorite = Adicionar aos favoritos
editor-host-placeholder = nome, IP ou alias do ssh_config
editor-user-placeholder = ex.: root
editor-identity-placeholder = padrão do OpenSSH (~/.ssh)
editor-openssh-decides = definido pelo OpenSSH ao conectar
editor-inherited = Herdado do OpenSSH
editor-overridden = Definido no Termora (no OpenSSH: { $value })
editor-linked = SSH · vinculada ao OpenSSH
editor-alias = Apelido em ~/.ssh/config
editor-alias-server = Apelido em ~/.ssh/config · servidor { $server }
editor-alias-missing = Este apelido não está mais em ~/.ssh/config: usuário, porta e chave que vinham de lá não serão usados.
editor-openssh-others = Também vale para este servidor, de ~/.ssh/config: { $options }. O Termora não edita estas opções.
editor-secret-saved = Salva no chaveiro
editor-secret-show = Mostrar
editor-secret-hide = Ocultar
editor-secret-none = Nenhuma credencial salva
editor-secret-removing = Será removida ao salvar
editor-secret-add = Adicionar…
editor-secret-undo = Desfazer
editor-command-placeholder = shell padrão
editor-directory-placeholder = diretório pessoal
editor-jump-placeholder = usuário@host:porta, separados por vírgula
editor-optional = opcional
editor-tags-placeholder = separadas por vírgula
editor-secret-any = Credencial de autenticação (senha ou passphrase da chave)
editor-secret-password = Senha
editor-secret-passphrase = Passphrase da chave privada
editor-secret-replace = Alterar…
editor-secret-remove = Remover
editor-secret-keyring = Guardada no chaveiro do sistema, nunca nos arquivos do Termora.
ssh-close-terminal = Fechar terminal
editor-saving = Salvando…
sftp-hide = Ocultar painel (as transferências continuam)
sftp-disconnect = Desconectar
sftp-state-error = Erro
sftp-edit-path = Digitar caminho
sftp-hide-hidden = Ocultar arquivos ocultos
sftp-empty = Pasta vazia
sftp-download-to = Baixar para…
sftp-transfers = Transferências
sftp-transfers-pending = { $count } em andamento
sftp-busy = Ainda há transferências para { $name }; aguarde ou cancele antes.
files-docked = Os arquivos de { $name } estão abertos no gerenciador de arquivos (Ctrl+Shift+E mostra ou oculta).
status-transfers = { $count ->
    [one] { $count } transferência · { $server }
   *[other] { $count } transferências · { $server }
}
sftp-name-exists = “{ $name }” já existe aqui; escolha outro nome
sftp-disconnect-body = { $count ->
    [one] Desconectar cancela { $count } transferência em andamento.
   *[other] Desconectar cancela { $count } transferências em andamento.
}
sftp-disconnect-tooltip = Desconectar SFTP
sftp-delete-file-title = Excluir arquivo remoto?
sftp-delete-dir-title = Excluir pasta remota?
sftp-delete-file-note = O arquivo será excluído permanentemente do servidor remoto.
sftp-delete-dir-note = A pasta será excluída do servidor remoto; só pastas vazias podem ser excluídas.
sftp-delete-file-action = Excluir arquivo
sftp-delete-dir-action = Excluir pasta
sftp-remote-files = Arquivos remotos
sftp-column-name = Nome
sftp-column-size = Tamanho
sftp-cancel-transfer = Cancelar transferência
files-maximize = Maximizar
files-restore = Restaurar tamanho
sftp-no-transfers = Nenhuma transferência ainda
sftp-column-modified = Modificado
sftp-column-permissions = Permissões
sftp-column-owner = Proprietário
sftp-column-group = Grupo
sftp-no-match = Nenhum arquivo corresponde ao filtro
sftp-filter = Filtrar arquivos…
sftp-items = { $count ->
    [0] 0 itens
    [one] { $count } item
   *[other] { $count } itens
}
files-position = Gerenciador de arquivos à direita
files-position-description = Lista compacta ao lado do terminal em vez da tabela abaixo dele
sftp-items-filtered = { $count } de { $total } itens

commands-title = Comandos
commands-new = Novo comando
commands-new-folder = Nova pasta
commands-search = Buscar comandos...
commands-all = TODOS OS COMANDOS
commands-no-match = Nenhum comando encontrado
commands-prepare-terminal = Preparar para terminal
commands-prepare-broadcast = Preparar broadcast
commands-copy = Copiar comando
commands-copy-short = Copiar
commands-edit-short = Editar
commands-favorite = Adicionar aos favoritos
commands-move = Mover para…
commands-move-title = Mover comando
commands-move-confirm = Mover
commands-none-selected = Selecione um comando na barra lateral.
commands-root = Sem pasta
commands-edit-title = Editar comando
commands-command = Comando
commands-command-placeholder = Uma linha, como seria digitada no terminal
commands-storage-note = Salvar não executa o comando. A biblioteca fica neste computador e não é um cofre: não inclua senhas, tokens ou outras credenciais.
commands-problem-name = O nome aceita até { $limit } caracteres.
commands-problem-description = A descrição aceita até { $limit } caracteres.
commands-problem-taken = Já existe um item com este nome nesta pasta.
commands-gone = O comando não existe mais.
commands-delete-title = Excluir comando?
commands-delete-body = “{ $name }” será removido da biblioteca. Esta ação não pode ser desfeita.
commands-delete-folder-title = Excluir pasta?
commands-empty-title = Nenhum comando salvo
commands-empty-body = Guarde os comandos que você usa com frequência. Eles são revisados no compositor antes de qualquer envio.
commands-add-examples = Adicionar exemplos
commands-add-examples-tooltip = Cria três pastas com comandos de consulta. Revise antes de usar: a saída pode conter dados sensíveis.
commands-example-linux = Diagnóstico Linux
commands-example-uptime = Uptime do servidor
commands-example-disk = Espaço em disco
commands-example-memory = Uso de memória
commands-example-hostname = Identificar servidor
commands-example-processes = Processos ativos
commands-example-pods = Listar pods
commands-example-nodes = Listar nodes
commands-example-network = Rede
commands-example-addresses = Endereços de rede
commands-example-ports = Portas em escuta
command-problem-empty = Digite um comando.
command-problem-lines = Só é aceita uma linha por vez. Remova as quebras de linha.
command-problem-control = O texto contém caracteres de controle ou tabulações. Remova-os para continuar.
command-problem-invisible = O texto contém caracteres invisíveis que mudam sua leitura. Remova-os para continuar.
command-problem-long = O comando excede o limite de 4095 bytes de uma linha de terminal.
composer-single = Destino:
composer-single-fixed = Destino fixado:
composer-single-unavailable = { $name } não está disponível. Nada será enviado.
composer-local-terminal = Terminal local
composer-use-broadcast = Usar broadcast
composer-use-broadcast-tooltip = Envia para os terminais que você marcar na barra lateral
composer-replace-title = Substituir o rascunho?
composer-replace-body = O compositor já tem um comando que não foi enviado. Ele será trocado por:
composer-replace-keep = Manter rascunho
composer-replace-confirm = Substituir
commands-count = { $count ->
    [0] nenhum comando
    [one] { $count } comando
   *[other] { $count } comandos
}
commands-folder-count = { $count ->
    [0] nenhuma pasta
    [one] { $count } pasta
   *[other] { $count } pastas
}
commands-delete-folder-body = { $count ->
    [0] A pasta “{ $name }” será excluída. Esta ação não pode ser desfeita.
    [one] A pasta “{ $name }” e { $count } comando dentro dela serão excluídos. Esta ação não pode ser desfeita.
   *[other] A pasta “{ $name }” e { $count } comandos dentro dela serão excluídos. Esta ação não pode ser desfeita.
}
composer-send = Enviar para { $name }
composer-context = Verifique se o terminal está pronto para receber comandos.
composer-tab = Enviar comando

history-tab-connections = Conexões
history-tab-commands = Comandos
history-search = Buscar envios...
history-filter-destination = Destino
history-filter-outcome = Resultado
history-today = Hoje
history-yesterday = Ontem
history-commands-empty = Nenhum comando no histórico.
history-no-match = Nenhum envio encontrado.
history-more = Mostrar mais
history-count-filtered = { $shown } de { $count } registros
history-clear-commands = Limpar histórico de comandos…
history-clear-action = Limpar…
history-prepare = Preparar novo envio
history-save = Salvar em comandos
history-back = Ver todos os envios
history-single = Terminal único
history-note = Enfileirado não confirma a entrega ou a execução do comando no terminal.
history-delete-title = Excluir registro?
history-delete-body = “{ $command }” será removido do histórico. Esta ação não pode ser desfeita.
history-clear-title = Limpar histórico de comandos?
history-offer = A gravação está desligada. Ligada, ela guarda neste computador, em texto claro, os comandos enviados pelo compositor. O histórico do Termora não registra o que você digita diretamente no terminal; o shell pode ter o seu próprio histórico.
history-enable = Ligar gravação
history-not-recorded = Comando não registrado
history-error = Não foi possível acessar o histórico: { $error }
composer-unrecorded = Não registrar este envio
composer-unrecorded-tooltip = Use para comandos com senhas, tokens ou outros dados sensíveis
composer-use-active = Usar terminal ativo
composer-use-active-tooltip = Envia só para o terminal em foco agora
settings-history = Histórico de comandos
settings-history-record = Salvar histórico de comandos
settings-history-record-description = Guarda neste computador, em texto claro, os comandos enviados pelo compositor. Não é um cofre de credenciais.
settings-history-days = Manter por
settings-history-days-description = Registros mais antigos são removidos ao abrir o Termora e a cada envio.
settings-history-days-value = { $days } dias
settings-history-entries = Limite de registros
settings-history-clear = Limpar histórico de comandos
settings-history-clear-description = Não afeta sessões, conexões nem comandos salvos.
history-count = { $count ->
    [0] nenhum registro
    [one] { $count } registro
   *[other] { $count } registros
}
history-destinations = { $count ->
    [one] { $count } destino
   *[other] { $count } destinos
}
history-removed = { $count ->
    [0] Nenhum registro removido.
    [one] { $count } registro removido.
   *[other] { $count } registros removidos.
}
history-clear-body = { $count ->
    [0] Não há registros para remover.
    [one] { $count } registro será removido. Sessões, conexões e comandos salvos não são afetados. Cópias de segurança não são alteradas.
   *[other] { $count } registros serão removidos. Sessões, conexões e comandos salvos não são afetados. Cópias de segurança não são alteradas.
}
history-clear-filters = Limpar filtros
history-original = Destinos originais
history-date = { $day }/{ $month }/{ $year }

# Consolidação
find-clear = Limpar busca
find-close = Fechar busca
shortcut-remove = Remover atalho
profile-remove = Remover perfil
color-scheme-options = Opções do esquema de cores
expand = Expandir
collapse = Recolher
password-delete = Excluir senha
password-delete-ask = Excluir “{ $name }”?
sessions-delete-anyway = Excluir mesmo assim
sessions-delete-secret-kept = Não foi possível remover a senha do chaveiro: { $error }

    Cancele para tentar mais tarde. Excluir mesmo assim deixa a senha no chaveiro, sem sessão que a use.
sftp-pick-stale = Nada foi transferido: a pasta ou o servidor mudou durante a escolha dos arquivos.
exit-transfers-body = { $count ->
    [one] Há uma transferência de arquivo
   *[other] Há { $count } transferências de arquivos
} em andamento. Sair agora cancela o que falta e pode deixar arquivos temporários incompletos no destino.
sessions-db-error = Não foi possível abrir suas sessões
sessions-db-hint = O arquivo não foi alterado. Os terminais continuam funcionando; novas sessões só podem ser salvas quando ele abrir.
reconnect-changed-title = Conectar a outro destino?
reconnect-changed-body = A sessão foi editada depois que esta aba foi aberta.

    Antes: { $from }
    Agora: { $to }
reconnect-changed-confirm = Conectar

# Settings dialog
history-clear-connections = Limpar histórico de conexões…
history-clear-connections-title = Limpar histórico de conexões?
history-clear-connections-body = Todos os registros ({ $count }) serão removidos. Sessões, comandos salvos e conexões abertas não são afetados. Esta ação não pode ser desfeita.
history-killed = Interrompida
history-no-connection = Nenhuma conexão encontrada.
history-reopen = Clique para conectar novamente.
history-search-connections = Buscar conexões...
settings-back = Voltar
settings-behavior = Comportamento
settings-choose = Escolher…
settings-close = Fechar
settings-saved = Alterações salvas automaticamente
settings-downloads = Pasta de downloads
settings-downloads-default = Pasta Downloads do seu usuário
settings-downloads-description = Local padrão para salvar arquivos recebidos.
settings-downloads-missing = Esta pasta não existe. Os downloads ficam bloqueados até que outra seja escolhida.
settings-file-manager = Gerenciador de arquivos
settings-focus-follow-description = Ativa o foco de digitação ao mover o ponteiro sobre uma divisão.
settings-interface = Interface
settings-manage = Gerenciar…
settings-manage-schemes = Gerenciar esquemas de cores…
settings-page-advanced = Avançado
settings-page-advanced-description = Perfis, detalhes da fonte e valores padrão.
settings-page-appearance = Aparência
settings-page-appearance-description = Tema da interface e cores do terminal.
settings-page-files = Arquivos SFTP
settings-page-files-description = Gerenciador de arquivos e transferências.
settings-page-privacy = Privacidade
settings-page-privacy-description = O que o Termora registra neste computador.
settings-page-shortcuts = Atalhos
settings-page-shortcuts-description = Combinações de teclas do aplicativo.
settings-page-ssh = Conexões SSH
settings-page-ssh-description = Túneis e senhas salvas.
settings-page-terminal = Terminal
settings-page-terminal-description = Fonte, rolagem e divisões.
settings-parallel = Transferências simultâneas
settings-parallel-description = Número máximo de transferências SFTP em andamento ao mesmo tempo.
settings-passwords = Senhas salvas
settings-passwords-description = Guardadas no chaveiro do sistema.
settings-privacy-note = O histórico de conexões é separado: guarda as últimas 1.000 conexões e é limpo na área Histórico.
settings-profiles = Perfis de terminal
settings-profiles-description = Comando, diretório e cores de novas abas.
settings-graphics = Vídeo
settings-use-gpu = Usar a placa de vídeo
settings-use-gpu-description = Deixa a interface rápida. Desligue só se o Termora congelar ou fechar sozinho por falha do driver de vídeo. Vale na próxima vez que ele for aberto.
settings-restore = Valores padrão
settings-restore-preferences = Restaurar preferências padrão
settings-restore-action = Restaurar…
settings-restore-confirm = Restaurar preferências
settings-restore-description = Aparência, terminal, conexões e arquivos. Seus dados não são excluídos.
settings-restore-title = Restaurar preferências padrão?
settings-restore-body = As preferências de aparência, terminal, conexões e arquivos serão restauradas para os valores originais do Termora. Suas sessões, senhas, comandos salvos, perfis e históricos não serão excluídos. Os atalhos e as preferências de privacidade não serão alterados.
settings-scrollback = Histórico de rolagem
settings-scrollback-description = Quantidade máxima de linhas mantidas por novo terminal. Valores maiores aumentam o consumo de memória.
settings-scrollback-value = { $lines } linhas
settings-seconds = { $seconds } segundos
settings-shortcut-search = Buscar ação ou combinação de teclas...
settings-shortcuts-fixed = Atalhos fixos
settings-shortcuts-fixed-note = Atalhos fixos não podem ser alterados nem atribuídos a outra ação.
settings-shortcuts-none = Nenhum atalho encontrado.
settings-shortcuts-restore = Restaurar atalhos
settings-shortcuts-restore-title = Restaurar todos os atalhos?
settings-shortcuts-restore-body = Todas as combinações personalizadas voltam ao padrão. As demais preferências não mudam.
settings-ssh-note = Endereço, autenticação e tempo de conexão são definidos em cada sessão. Os encaminhamentos são gerenciados na área Túneis.
theme-colors = Usar as cores do tema
theme-colors-description = O terminal acompanha o tema escolhido. Desligue para usar outro esquema de cores.
settings-terminal-colors = Cores do terminal
settings-transfers = Transferências
settings-tunnel-timeout = Tempo adicional para iniciar túneis
settings-tunnel-timeout-description = Tempo adicional para aguardar a confirmação dos encaminhamentos SSH.
settings-use-default = Usar padrão
sftp-download-dir-missing = A pasta de downloads { $path } não existe. Escolha outra em Configurações → Arquivos SFTP.
shortcut-context-composer = No compositor de comandos
shortcut-context-global = Em todo o aplicativo
shortcut-context-lists = Nas listas
shortcut-fixed-actions = Ações do item selecionado
shortcut-fixed-cancel = Cancelar ou fechar
shortcut-fixed-files = Mostrar arquivos SFTP
shortcut-fixed-move = Mover a seleção
shortcut-fixed-open = Abrir o item selecionado
shortcut-fixed-rename = Renomear o item selecionado
shortcut-fixed-send = Enviar o comando
shortcut-refused-fixed = { $binding } é um atalho fixo ({ $action }). Pressione outra combinação.
shortcut-refused-typing = { $binding } é usado para digitar. Use Ctrl, Alt ou Super.
settings-profiles-empty = Nenhum perfil criado. Novas abas usam o seu shell padrão.

# Keyring
keyring-waiting = Consultando o chaveiro…
keyring-unavailable = Não foi possível acessar o chaveiro do sistema.
keyring-refused = O acesso ao chaveiro foi recusado.
keyring-cancelled = Operação cancelada.
keyring-no-collection = O chaveiro do sistema ainda não tem uma coleção padrão.
keyring-not-found = A senha não está mais no chaveiro.
keyring-exists = Já existe uma senha com esse nome.
keyring-destination-gone = O terminal original não está mais disponível. Nenhuma senha foi inserida.
keyring-session-changed = A sessão foi alterada durante a consulta ao chaveiro.
keyring-retry = Tentar novamente
keyring-skip = Digitar a senha no terminal
keyring-not-connected = A nova conexão não foi iniciada: { $names }. Nenhuma senha foi usada. As conexões já abertas não são afetadas.
keyring-not-saved = A última alteração de senha não foi salva.
passwords-empty = Nenhuma senha salva.
passwords-empty-description = As senhas são armazenadas no chaveiro do sistema.

# Resilience
sftp-connection-lost = A conexão SFTP foi encerrada.
sftp-reconnect = Reconectar
sftp-dropped = A conexão foi encerrada durante a transferência.
sftp-residue = Um arquivo temporário pode ter permanecido no destino.
sftp-cancelling = Cancelando…
sftp-retry = Tentar novamente
sftp-source-missing = O arquivo local não existe mais.
sftp-destination-taken = O servidor não aceitou o nome final; talvez já exista um arquivo com ele. Nada foi substituído.
sftp-unusable-name = “{ $name }” contém caracteres que o SFTP não aceita.
tunnel-error-host-key-new = A identidade do servidor SSH ainda não é conhecida. Verifique-a antes de tentar novamente.
tunnel-error-host-key-changed = A chave de identificação do servidor SSH foi alterada. Verifique a identidade do servidor antes de tentar novamente.
tunnel-error-jump = Não foi possível estabelecer a conexão por meio do servidor intermediário.
sftp-not-started = Não iniciada: a conexão foi encerrada.
session-log-start = Registrar log da sessão…
session-log-stop = Parar log da sessão
session-log-folder = Abrir pasta do log
session-log-save = Salvar log da sessão como
session-log-on = Registrando log
session-log-saved = Log salvo: { $file }
session-log-saved-tooltip =
    { $path }
    Clique para abrir a pasta.
session-log-failed = Falha no log da sessão
session-log-started = Log de sessão do Termora iniciado em:
session-log-ended = Log de sessão encerrado em:
session-log-overrun = O disco não acompanhou a saída do terminal.
close-tab-title = Fechar a aba?
close-tab-connected = “{ $name }” tem uma conexão SSH ativa. Fechar a aba vai desconectá-la.
close-tab-running = Ainda há um programa em execução em “{ $name }”. Fechar a aba vai encerrá-lo.
close-tab-transfers = { $count ->
    [one] Há uma transferência de arquivo em andamento, que será cancelada.
   *[other] Há { $count } transferências de arquivos em andamento, que serão canceladas.
}
exit-connections-body = { $count ->
    [one] Há uma conexão SSH ativa, que será desconectada.
   *[other] Há { $count } conexões SSH ativas, que serão desconectadas.
}
exit-programs-body = { $count ->
    [one] Há um programa em execução em um terminal local, que será encerrado.
   *[other] Há programas em execução em { $count } terminais locais, que serão encerrados.
}
session-log-toggle = Iniciar ou parar log da sessão…
session-log-not-plain = Não é um arquivo comum.
sftp-session-moved = A sessão agora aponta para outro servidor, diferente do que esta aba está conectada. Reconecte a aba ou abra a sessão em uma nova.
paste-title = { $count ->
    [one] Colar uma linha com quebra?
   *[other] Colar { $count } linhas?
}
paste-production = Este é um servidor de produção. Confira os comandos antes de colar.
paste-stop-asking = Não perguntar novamente, exceto em produção
paste-confirm = Confirmar ao colar várias linhas
paste-confirm-description = Mostra o texto antes. Sessões de produção sempre perguntam.
data-help = Traga suas sessões de outro programa ou guarde uma cópia de segurança.
data-import-from = Importar sessões
data-export-title = Exportar
data-openssh-about = Vincula ao ~/.ssh/config
data-zash-about = Arquivo sessions.json
data-securecrt-about = Pasta Sessions
data-termora-source = Backup do Termora
data-termora-about = Arquivo JSON
data-export = Exportar backup
data-export-about = Salva as sessões em um arquivo JSON
data-passwords = Senhas importadas ficam no chaveiro do sistema. Num backup, elas só saem cifradas com uma senha que você escolhe.
data-exported-passwords = { $count ->
    [one] Com { $count } senha cifrada.
   *[other] Com { $count } senhas cifradas.
}
data-exported-missing = Senhas que não estavam mais no chaveiro: { $names }
data-open-folder = Abrir pasta
data-export-failed = Não foi possível salvar o backup.
data-export-empty = Não há sessões para exportar.
data-export-contents = { $count ->
    [one] { $count } sessão, com as configurações de conexão, tags e túneis.
   *[other] { $count } sessões, com as configurações de conexão, tags e túneis.
}
data-export-folders = { $count ->
    [one] A pasta em que está organizada.
   *[other] As { $count } pastas em que estão organizadas.
}
data-export-passwords = { $count ->
    [one] Incluir a senha salva de { $count } sessão
   *[other] Incluir as senhas salvas de { $count } sessões
}
data-export-passwords-menu = { $count ->
    [one] Incluir a senha do menu Senhas
   *[other] Incluir as { $count } senhas do menu Senhas
}
data-export-passwords-both = Incluir as senhas salvas: { $sessions } de sessões e { $menu } do menu Senhas
data-export-passphrase = Senha do backup
data-export-repeat = Repita a senha do backup
data-export-passphrase-about = As senhas vão cifradas, e só esta senha as abre ao restaurar. Ela não fica guardada: se for esquecida, só as sessões podem ser restauradas.
data-export-short = Use pelo menos { $count } caracteres.
data-export-mismatch = As duas senhas do backup são diferentes.
data-export-writing = Salvando o backup…
data-export-not-closed = Não foi possível cifrar as senhas.
data-export-without = Não inclui: comandos salvos, workspaces, histórico e preferências.
data-export-warning = O arquivo descreve seus servidores. Guarde-o em um local seguro.
data-export-go = Salvar backup…
import-title = Importar sessões
import-reading = Analisando sessões…
import-new = { $count ->
    [one] { $count } nova
   *[other] { $count } novas
}
import-duplicates = { $count ->
    [one] { $count } já existe
   *[other] { $count } já existem
}
import-skipped = { $count ->
    [one] { $count } ignorada
   *[other] { $count } ignoradas
}
import-select-shown = Selecionar todos os resultados
import-more = … e mais { $count }; use a busca para encontrá-las.
import-selected = { $count ->
    [one] { $count } selecionada
   *[other] { $count } selecionadas
}
import-exists = Já existe
import-skipped-title = { $count ->
    [one] { $count } item não pode ser importado
   *[other] { $count } itens não podem ser importados
}
import-safe = Vão para uma pasta nova. As sessões existentes não mudam, e senhas não são importadas.
import-safe-passwords = Vão para uma pasta nova. As sessões existentes não mudam, e as senhas ficam só no chaveiro do sistema.
import-passwords = Importar também as senhas
import-with-password = com senha
import-password-unsupported = senha em formato que não dá para ler
import-passphrase = Frase-mestra do { $source }
import-passphrase-wrong = Esta frase-mestra não abre as senhas. Corrija-a ou desmarque a importação das senhas. Nada foi importado.
import-backup-passphrase-wrong = Esta não é a senha deste backup. Corrija-a ou desmarque a importação das senhas. Nada foi importado.
import-passwords-keeping = Guardando as senhas no chaveiro…
import-passwords-kept = { $count ->
    [one] { $count } senha guardada no chaveiro do sistema.
   *[other] { $count } senhas guardadas no chaveiro do sistema.
}
import-passwords-left = { $count ->
    [one] { $count } senha não foi guardada.
   *[other] { $count } senhas não foram guardadas.
}
import-passwords-unread = Senhas que não puderam ser lidas: { $names }
import-go = { $count ->
    [one] Importar { $count } sessão
   *[other] Importar { $count } sessões
}
import-writing = Importando…
import-go-passwords = Importar só as senhas
import-only-passwords = Este backup não tem sessões, só senhas.
import-named-kept = { $count ->
    [one] { $count } senha do menu Senhas no chaveiro do sistema.
   *[other] { $count } senhas do menu Senhas no chaveiro do sistema.
}
import-named-different = Já existem no menu Senhas com outra senha e não foram trocadas: { $names }
import-named-none = Este backup não tem senhas do menu Senhas. Nada foi importado.
import-nothing = Nenhuma sessão foi encontrada.
import-nothing-valid = Nenhuma sessão válida foi encontrada.
import-all-known = Todas estas sessões já existem no Termora.
import-changed = Suas sessões mudaram durante a revisão. Confira a seleção novamente.
import-failed = Não foi possível concluir a importação. Nenhuma sessão foi adicionada.
import-done = Importação concluída
import-done-count = { $count ->
    [one] { $count } sessão importada.
   *[other] { $count } sessões importadas.
}
import-done-folder = Pasta: { $folder }
import-done-duplicates = { $count ->
    [one] { $count } sessão que já existia ficou de fora.
   *[other] { $count } sessões que já existiam ficaram de fora.
}
import-done-safe = Nenhuma sessão existente foi alterada.
import-reveal = Ver sessões importadas
import-missing = Arquivo não encontrado: { $path }
import-denied = Sem permissão para ler este arquivo.
import-unreadable = Não foi possível ler este arquivo.
import-not-termora = Este arquivo não é um backup do Termora.
import-not-zash = Este arquivo não é um sessions.json do Zashterminal.
import-newer = Este backup foi feito por um Termora mais novo (formato { $version }).
import-unsupported = sessões do tipo { $kind } não são suportadas
import-pattern = é um padrão, não um servidor
import-match = estes blocos não são importados
import-include = arquivos incluídos não são lidos
import-no-host = sem endereço de servidor
paste-cut = Só o início está visível. O texto tem { $chars } caracteres.
paste-show-all = Mostrar tudo
