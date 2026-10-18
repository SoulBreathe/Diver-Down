# Diver Down

**Idiomas:** [English](README.md) | Português (Brasil) (este arquivo)

Um app pequeno e multiplataforma que roteia **apenas o tráfego do Discord**
(chat, login e voz/vídeo/compartilhamento de tela) por uma VPN WireGuard,
enquanto o resto do seu sistema continua usando a conexão normal com a
internet. Roda nativamente no **Windows e no Linux** a partir de uma única
base de código em Rust, com uma única interface gráfica
([egui](https://github.com/emilk/egui)) que é igual nos dois sistemas.

Sem configurar proxy, sem extensão de navegador, sem "rotear tudo pela VPN
e torcer pro banco não perceber". Só o Discord, em túnel separado.

> **Sobre o nome:** Diver Down é o Stand do Narciso Anasui em _JoJo's
> Bizarre Adventure: Stone Ocean_ -- a habilidade dele é esconder coisas
> dentro de outros objetos sólidos sem ninguém perceber. Que, pensando
> bem, é uma descrição bem precisa do que esse app faz: esconde os pacotes
> do Discord dentro de um túnel WireGuard enquanto o resto da sua máquina
> segue a vida normalmente. Sem afiliação com o Hirohiko Araki, a Shueisha,
> ou qualquer usuário de Stand de verdade -- só um nome que combinou bem
> com um projeto hobby.

## Por que isso existe

Uma VPN de túnel completo manda _tudo_ pelo mesmo servidor, o que é um
exagero (e geralmente mais lento) se tudo que você quer é fazer suas
chamadas de voz parecerem vir de outro lugar, ou entrar num servidor do
Discord com restrição geográfica ou limitando sua região. Este app cria um
adaptador de rede virtual e diz pro sistema operacional "só os pacotes do
Discord passam por aqui" -- o resto (navegador, jogos, downloads) continua
usando sua conexão normal, sem nenhum impacto.

## Como funciona

O [sing-box](https://github.com/SagerNet/sing-box) cria um adaptador TUN
apoiado no seu túnel WireGuard, e uma regra de rota identifica o tráfego
**pelo nome do processo** (não por uma flag `--proxy-server`, que só
carrega TCP e silenciosamente descartaria voz/vídeo/compartilhamento de
tela). Tudo que esse processo envia passa pela VPN; o resto continua
usando a rota normal.

No Linux, o processo do Discord é procurado sob os nomes `Discord`,
`DiscordCanary`, `DiscordPTB`, `DiscordDevelopment`, `equibop` e `vesktop`
(cobre os builds oficiais `.deb`/`.tar.gz`, Flatpak e Snap, além dos
clientes alternativos populares com Vencord/Equicord embutido). A regra
`process_name` do sing-box precisa de root para enxergar os sockets de
outros processos no Linux, por isso o app também se eleva lá, assim como
no Windows (via UAC).

O `config.json` do sing-box gerado -- e o raciocínio por trás de cada campo
dele (por que `strict_route` fica desligado, por que o DNS precisa ser
sequestrado, por que o outbound "direct" precisa de um `bind_interface`
explícito, etc.) -- está documentado nos comentários de `src/config.rs`.

## Funcionalidades

- **Túnel exclusivo do Discord**, incluindo voz/vídeo/compartilhamento de
  tela (não só chat/login, que é tudo que uma flag simples de proxy
  conseguiria).
- **Uma base de código, os dois sistemas**: a mesma interface, a mesma
  lógica de túnel, o mesmo formato de configuração no Windows e no Linux.
- **Auto-recuperação**: verifica se a conectividade real continua
  funcionando depois que o túnel sobe e desfaz tudo automaticamente se ele
  quebrar sua conexão, além de uma checagem de saúde em segundo plano que
  reinicia o túnel se ele cair ou a rede mudar horas depois -- não só na
  inicialização.
- **Perfis de VPN salvos**: importe um `.conf` uma vez por provedor/servidor,
  depois troque entre eles num menu suspenso em vez de reimportar toda vez.
- **Falhas de elevação claras**: se o `pkexec`/UAC não conseguir rodar (sem
  agente polkit, prompt recusado, etc.), você recebe uma janela de erro
  visível com uma correção específica pra sua distro, em vez do app
  simplesmente não fazer nada.
- **Diagnóstico dentro do app**: interface de rede ativa, status do agente
  polkit, e um visualizador de log com botões de copiar/exportar, em vez de
  precisar ir caçar um arquivo de log manualmente.
- **Inicialização automática**: uma Tarefa Agendada no Windows, um serviço
  `systemd` como root no Linux, ambos esperando conectividade de rede real
  antes de discar pra VPN.

## Estrutura do projeto

```
src/
  main.rs          ponto de entrada: relançamento elevado, modo --tunnel-only, inicia a GUI
  config.rs         parsing do .conf + geração do config.json do sing-box (independente de SO)
  profiles.rs        perfis de VPN salvos (trocar de servidor sem reimportar um .conf)
  tunnel.rs          ciclo de vida start/stop/restart/rollback + monitor de saúde em background
  singbox.rs          baixa o sing-box (+ wintun no Windows), inicia/observa o processo
  gui.rs               a janela (egui), janela de erro de elevação, painel de log/diagnóstico
  platform/
    mod.rs               a interface multiplataforma (+ detecção/reinício do Discord)
    windows.rs            UAC, Tarefa Agendada, detecção de interface via `route print`/`netsh`
    linux.rs               pkexec (com detecção de polkit + preservação de DISPLAY/XAUTHORITY/
                           WAYLAND_DISPLAY), fallback sudo-no-terminal, serviço systemd
packaging/
  linux/               arquivo .desktop compartilhado pelo AUR, Flatpak e AppImage abaixo
  aur/PKGBUILD           pacote para Arch Linux (compila a partir de uma release do GitHub)
  flatpak/               esqueleto de manifesto Flatpak (veja a ressalva dentro do arquivo)
  appimage/build.sh       script de build do AppImage (precisa do `linuxdeploy`)
  windows/*.iss           script do instalador Inno Setup (não testado, veja Limitações conhecidas)
.github/workflows/ci.yml  GitHub Actions: build + test + clippy no Linux e Windows,
                           binários de release em tags `v*`
```

## Compilando

Requer uma toolchain Rust estável recente (`rustup.rs`).

```sh
# Linux (nativo)
cargo build --release
# binário em target/release/diver-down

# Windows, a partir de uma máquina Windows
cargo build --release
# binário em target\release\diver-down.exe

# Cross-compilando para Windows a partir do Linux (não testado neste
# ambiente -- precisa do target e de um linker mingw):
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

> **Nota sobre testes no Windows:** `src/platform/windows.rs` nunca foi
> compilado nem executado num Windows de verdade -- o ambiente de
> desenvolvimento onde isso começou só tinha uma toolchain Linux e nenhuma
> forma de conseguir um target/linker do Windows. Foi escrito contra as
> APIs Win32 equivalentes (`ShellExecuteW` para o prompt do UAC, `schtasks`
> para a Tarefa Agendada, `route print` + `netsh interface ipv4` para
> detecção da interface padrão) e compila corretamente por conta própria,
> mas precisa de um build real no Windows + um teste de fumaça antes de
> confiar nele. Tudo em `src/config.rs`, `src/tunnel.rs`, `src/singbox.rs`,
> `src/profiles.rs` e `src/platform/linux.rs` **foi** construído, linkado e
> testado (unit tests).

Builds no Linux precisam dos headers de desenvolvimento usuais de
GTK/X11/Wayland para o seletor de arquivos nativo e a janela (como
qualquer app egui/rfd) -- no Debian/Ubuntu:
`sudo apt install libgtk-3-dev libxcb1-dev libxkbcommon-dev`.

## Rodando

```sh
./diver-down
```

O app se relança elevado na primeira execução (um prompt "Autenticar" do
ambiente de trabalho via `pkexec` no Linux, um prompt do UAC no Windows) --
criar um adaptador TUN precisa disso. A partir daí: clique em **Select VPN
config file & Install**, escolha um `.conf` do WireGuard fornecido pelo seu
provedor de VPN, e o app baixa o sing-box (e o wintun, no Windows), monta o
`config.json` e inicia o túnel -- desfazendo tudo automaticamente se sua
conexão quebrar.

O estado do app (o binário do sing-box baixado, o `config.json`, os perfis
salvos e os logs) fica ao lado do executável no Windows (combinando com a
Tarefa Agendada dele), e em `~/.local/share/diver-down` no Linux (um
serviço systemd precisa de um caminho estável, não de onde quer que o
binário tenha sido executado).

### Internals da inicialização automática

- **Windows:** uma Tarefa Agendada chamada `DiverDown`, rodando o binário
  com `--tunnel-only` no logon com um atraso de 20s.
- **Linux:** um serviço `systemd` em `/etc/systemd/system/diver-down.service`,
  habilitado com `systemctl enable`, rodando o binário com `--tunnel-only`
  depois do `network-online.target`.

`--tunnel-only` é o ponto de entrada headless (`src/tunnel.rs::run_headless`):
sem janela, espera conectividade de verdade (o sing-box disca seu endpoint
WireGuard uma única vez e nunca tenta de novo, então começar cedo demais
deixa um túnel morto), atualiza qual adaptador físico o outbound "direct"
usa, e tenta de novo algumas vezes se o log mostrar uma falha de discagem
antes de desistir. Uma vez saudável, inicia o mesmo monitor de saúde em
segundo plano que a GUI usa.

## Detalhes da elevação (Linux)

Criar um adaptador TUN e mudar rotas precisa de root, então o app se
relança elevado no Linux da mesma forma que faz no Windows (UAC):

1. Primeiro checa se há um agente de autenticação polkit rodando (GNOME,
   KDE, MATE, XFCE, LXQt, Hyprland, ...). Se encontrar um, tenta o
   `pkexec`, com `DISPLAY`/`XAUTHORITY`/`WAYLAND_DISPLAY` explicitamente
   repassados (a whitelist do próprio `pkexec` costuma descartar o
   `WAYLAND_DISPLAY`, uma causa comum de bugs tipo "funciona no X11 mas
   não no Wayland").
2. O exit status real do `pkexec` é checado, não só se ele iniciou -- um
   prompt recusado ou um agente ausente faz ele falhar rápido, o que é
   tratado como uma falha de verdade em vez de simplesmente não fazer
   nada.
3. Se não houver nenhum agente polkit, ou o `pkexec` falhar, cai no
   fallback de abrir um terminal com um prompt `sudo` (com as mesmas
   variáveis de ambiente repassadas).
4. Se _isso_ também falhar, o erro é registrado no stderr, em
   `<app_dir>/elevation.log`, enviado como notificação do ambiente de
   trabalho se o `notify-send` estiver disponível, e mostrado numa pequena
   janela de erro com o agente polkit detectado e um comando de instalação
   específico pra sua distro (`pacman`/`apt`/`dnf`/`zypper`) que você pode
   copiar com um clique.

## Painel de diagnóstico

A janela principal tem uma seção colapsável **Diagnostics** mostrando a
interface de rede ativa no momento, o agente polkit detectado (Linux), e
um visualizador de log combinando o final de `sing-box.log`,
`elevation.log` e `health.log`, com botões **Copy log** e **Export
diagnostic file** -- útil tanto pra debugar você mesmo quanto pra anexar
num relato de bug.

## Limitações conhecidas

- **Qualquer janela do Discord é tunelada enquanto o túnel estiver
  rodando** -- o matching é por nome de processo, não por uma flag de
  lançamento.
- **O matching `process_name` no Linux precisa de root**, pelo mesmo
  motivo do requisito de Administrador no Windows.
- Soluções de segurança corporativa/gerenciada provavelmente vão sinalizar
  isso -- um app que se auto-eleva e cria um adaptador de rede virtual se
  parece exatamente com o que esse tipo de ferramenta é feita para
  detectar.
- `src/platform/windows.rs` não foi verificado em hardware real (veja a
  nota em "Compilando" acima) e deveria passar por um teste de fumaça real
  antes de confiar nele numa release.
- **cgroups/namespaces no lugar de `process_name`:** as regras de rota do
  sing-box (na versão 1.12) não expõem matching por cgroup, só
  `process_name`, `process_path`, `user`/`user_id` -- não existe
  funcionalidade upstream pra construir isso em cima hoje.
- **Discord via Flatpak/Snap e o limite de 15 caracteres do `comm`:** o
  matching por nome de processo deve funcionar a partir do namespace de
  PID raiz independente do isolamento do Flatpak, mas o campo `comm` do
  Linux trunca em 15 caracteres -- `DiscordDevelopment` (18 caracteres)
  vira `DiscordDevelopm`, então o matching desse canal específico pode
  falhar silenciosamente. Sinalizado aqui já que verificar isso exige uma
  instalação real do Discord via Flatpak/Snap.
- **Ícone de bandeja/tray:** não implementado. O `eframe`/`egui` é dono do
  event loop da janela, então um tray icon de verdade precisa de uma crate
  separada (ex.: `tray-icon`) plugada no event loop do winit dele, o que
  exige teste interativo real nos dois sistemas pra acertar o
  comportamento de minimizar/restaurar/clicar.
- **Sem assinatura de código** no build do Windows, então o SmartScreen vai
  avisar na primeira execução até que (e a menos que) um certificado seja
  configurado.
- **Sem testes de integração contra um servidor WireGuard real** -- os
  testes de hoje cobrem só o parsing do `.conf` e a geração do
  `config.json` (`src/config.rs`, `src/profiles.rs`).

## Contribuindo

Issues e PRs são bem-vindos. Se você mexer em
`src/platform/windows.rs`, um teste de fumaça real no Windows vale mais
que qualquer quantidade de revisão de código.

## Licença

MIT.
