<div align="center">
  <img src="assets/Banner.jpg" alt="Banner do Diver Down" />
  <br />
  <br />
  <p><strong>Idiomas:</strong> <a href="README.md">English</a> | Português (Brasil) (este arquivo)</p>
</div>

# Diver Down

**Envie apenas o Discord por uma VPN WireGuard. Mantenha todo o resto na sua conexão normal.**

O Diver Down é um aplicativo desktop leve, desenvolvido em Rust para Windows e Linux. Ele usa sing-box para rotear o tráfego selecionado da família Discord por um servidor WireGuard, enquanto o restante do sistema continua usando a conexão normal. A interface é construída com [egui](https://github.com/emilk/egui).

## Sumário

- [Por que usar?](#por-que-usar)
- [Início rápido](#início-rápido)
- [Clientes suportados](#clientes-suportados)
- [Recursos](#recursos)
- [Instalação](#instalação)
- [Como funciona](#como-funciona)
- [Segurança e privilégios](#segurança-e-privilégios)
- [Solução de problemas](#solução-de-problemas)
- [Compilação a partir do código](#compilação-a-partir-do-código)
- [Estrutura do projeto](#estrutura-do-projeto)
- [Limitações conhecidas](#limitações-conhecidas)
- [Contribuindo](#contribuindo)
- [Licença](#licença)

## Por que usar?

Uma VPN de túnel completo envia todos os aplicativos pela VPN. O Diver Down cria a interface TUN `diver-down` e aplica split-tunnel baseado em processos.

| Tráfego                     | Rota                                             | Resultado                                                                             |
| --------------------------- | ------------------------------------------------ | ------------------------------------------------------------------------------------- |
| Clientes da família Discord | TUN `diver-down` para o outbound WireGuard `vpn` | O tráfego selecionado usa a VPN.                                                      |
| Todo o resto                | Interface física para o outbound `direct`        | Navegadores, jogos, downloads e outros aplicativos continuam usando a conexão normal. |

## Início rápido

1. Baixe o artefato adequado na [página de Releases do GitHub](https://github.com/SoulBreathe/Diver-Down/releases).
2. Instale ou inicie o Diver Down seguindo as instruções em [Instalação](#instalação).
3. Abra o aplicativo e selecione um arquivo `.conf` do WireGuard quando solicitado.
4. Escolha um perfil salvo e conecte o túnel.
5. Use **Abrir Discord** ou **Abrir Equibop** para iniciar o cliente selecionado depois que o túnel estiver pronto.

## Clientes suportados

O filtro de processos reconhece os seguintes clientes:

| Cliente            | Variantes suportadas                                                          |
| ------------------ | ----------------------------------------------------------------------------- |
| Discord            | Stable, Canary, PTB, Development e Discord Phoenix                            |
| Equibop            | Cliente desktop Equibop                                                       |
| Vencord e Equicord | Instalações que expõem seu próprio nome de processo ou um processo do Discord |
| Vesktop            | Cliente desktop Vesktop                                                       |

### Por que Abrir Discord ou Abrir Equibop reinicia apenas o cliente selecionado?

A ação primeiro encerra as instâncias antigas do cliente selecionado, aguarda brevemente a liberação dos locks do Electron ou Phoenix e então inicia esse cliente novamente. Isso garante que o novo processo seja criado depois que o túnel estiver pronto sem interromper outro cliente suportado. Abrir o Discord não encerra o Equibop, e abrir o Equibop não encerra o Discord.

## Recursos

- **Split-tunnel do Discord:** Voz, vídeo, compartilhamento de tela e tráfego UDP dos clientes selecionados.
- **Suporte ao Discord Phoenix:** Detecção de processos e abertura por atualizador ou instalação independente no Windows e Linux.
- **Reinício do cliente antes da abertura:** Ajuda a evitar que um cliente iniciado durante o boot escape do roteamento por processo pretendido.
- **Perfis:** Importe configurações WireGuard uma vez e alterne entre perfis VPN salvos.
- **Telemetria em tempo real:** Duração do túnel, taxas de download e upload, alvos e PIDs ativos, endpoint WireGuard e latência medida pelo túnel.
- **Diagnósticos:** Logs recolhíveis em tempo real com ações para copiar e exportar.
- **Bandeja do sistema:** Fechar a janela a oculta quando a bandeja está disponível; a bandeja pode restaurar e focar a janela ou abrir seu menu de contexto.
- **Auto-recuperação do túnel:** Verificações de conectividade e um monitor em segundo plano podem reiniciar ou desfazer o túnel quando necessário.
- **Inicialização automática:** Integração com Tarefa Agendada no Windows e systemd no Linux.
- **Arquivos protegidos:** Arquivos de configuração e perfis usam permissões restritivas adequadas a cada sistema operacional.
- **Confirmação de saída:** Quando o túnel está ativo, **Desconectar e sair**, **Sair mantendo o túnel ativo** e **Cancelar** deixam explícita a consequência de fechar a GUI.

> A latência exibida é uma medição HTTP ponta a ponta pelo túnel. Por isso, normalmente é maior que o ping UDP interno exibido pelo Discord em chamadas de voz.

## Instalação

### Artefatos da release

| Plataforma  | Artefato                          | Uso                                                     |
| ----------- | --------------------------------- | ------------------------------------------------------- |
| Windows     | `Diver-Down-Setup.exe`            | Instalador com a elevação UAC normal do Windows.        |
| Windows     | `Diver-Down-Portable-Windows.exe` | Executável portátil sem instalação.                     |
| Linux       | `Diver-Down-Linux.AppImage`       | Execução direta sem instalação no sistema.              |
| Linux       | `diver-down-linux-amd64.tar.gz`   | Instalação com `install.sh` ou uso do binário extraído. |
| Linux       | `install.sh`                      | Script avulso para instalar o arquivo Linux.            |
| Arch Linux  | `packaging/aur/PKGBUILD`          | Compilação do pacote com `makepkg`.                     |
| NixOS e Nix | `flake.nix`                       | Compilação ou execução do pacote com Nix Flakes.        |

### Windows

Baixe `Diver-Down-Setup.exe` na página da release e execute-o aceitando o UAC normal. O executável portátil pode ser executado diretamente quando não for desejada uma instalação.

O instalador normalmente coloca os arquivos do aplicativo em `C:\Program Files\Diver Down`. Ele pode criar atalhos no Menu Iniciar e na Área de Trabalho. Os arquivos de runtime, perfis e logs instalados são gerenciados pelo aplicativo e pelo desinstalador.

Para gerar o instalador localmente:

```powershell
cargo build --release --locked
iscc packaging\windows\diver-down.iss
```

### Linux

Execute o AppImage diretamente:

```sh
chmod +x Diver-Down-Linux.AppImage
./Diver-Down-Linux.AppImage
```

Instale o arquivo da release a partir de um checkout do repositório:

```sh
./packaging/linux/install.sh diver-down-linux-amd64.tar.gz
```

A release também contém um script avulso. Ele não precisa do diretório `packaging/linux/`, pois baixa sozinho o arquivo desktop e o ícone:

```sh
curl -fsSL https://raw.githubusercontent.com/SoulBreathe/Diver-Down/v0.1.22/packaging/linux/install.sh -o install.sh
chmod +x install.sh
./install.sh --version 0.1.22
```

Para instalar globalmente ou remover a instalação:

```sh
sudo ./packaging/linux/install.sh --system diver-down-linux-amd64.tar.gz
./packaging/linux/install.sh --uninstall
```

A GUI Linux roda como o usuário da sessão. É necessário um agente Polkit gráfico para elevar o túnel sob demanda, como `polkit-gnome` ou `lxqt-policykit`. A bandeja também precisa da biblioteca de runtime `libayatana-appindicator`. No Debian ou Ubuntu, instale os pacotes da distribuição correspondentes ao agente e a essa biblioteca antes de executar o aplicativo.

### Arch Linux e AUR

Compile o pacote a partir do repositório:

```sh
git clone https://github.com/SoulBreathe/Diver-Down.git
cd Diver-Down/packaging/aur
makepkg -si
```

O pacote declara `gtk3`, `libayatana-appindicator`, `libxkbcommon`, `wayland` e `polkit` como dependências de runtime. Um agente Polkit gráfico é listado como dependência opcional.

### NixOS e Nix Flakes

Execute ou instale o pacote usando o Flake do repositório:

```sh
nix run github:SoulBreathe/Diver-Down
nix profile install github:SoulBreathe/Diver-Down
```

Uma configuração declarativa do NixOS ou Home Manager pode incluir o pacote assim:

```nix
{
  inputs.diver-down.url = "github:SoulBreathe/Diver-Down";

  environment.systemPackages = [
    inputs.diver-down.packages.${pkgs.system}.default
  ];
}
```

> Na primeira execução no Linux, selecione um arquivo `.conf` do WireGuard. Os dados de runtime pertencentes ao usuário são criados em `~/.local/share/diver-down`; as operações privilegiadas do túnel são solicitadas somente quando necessárias.

## Como funciona

O aplicativo lê um arquivo `.conf` do WireGuard e gera uma configuração do sing-box. O modelo de roteamento é:

```text
Discord / Equibop / Vesktop ──▶ TUN "diver-down" ──▶ sing-box ──▶ outbound "vpn" ──▶ servidor WireGuard
Todo o resto ──▶ interface física ──▶ outbound "direct" ──▶ Internet
```

A API local compatível com Clash escuta somente em `127.0.0.1:19090`. O `secret` é gerado aleatoriamente e a telemetria autentica usando o token `Bearer`. A API é usada para solicitar medições de latência pelo outbound `vpn` do sing-box. Os arquivos baixados do sing-box e do Wintun são verificados com SHA-256 antes da instalação.

## Segurança e privilégios

| Plataforma | GUI                                                                                                    | Operações privilegiadas                                                                                                   |
| ---------- | ------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- |
| Windows    | Executa no contexto normal do usuário desktop.                                                         | O UAC do Windows é solicitado para criar a TUN, alterar rotas e gerenciar serviço ou tarefa.                              |
| Linux      | Executa sem root, preservando o Wayland, o D-Bus da sessão, a bandeja e o ambiente `$HOME` do usuário. | A GUI chama o subcomando validado `--linux-helper` através de `pkexec` somente para ações de TUN, rotas, túnel e systemd. |

O helper Linux aceita ações explícitas como `start`, `stop`, `restart`, `autostart-enable` e `autostart-disable`, valida o diretório da aplicação e usa somente o sing-box local e o `config.json` local. Os clientes da família Discord são abertos como o usuário da sessão.

## Solução de problemas

| Problema                                    | O que verificar                                                                                                                                                                           |
| ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| O diálogo Polkit não aparece no Linux       | Inicie um agente gráfico como `polkit-gnome` ou `lxqt-policykit` na sessão desktop. Não inicie a GUI com `sudo`.                                                                          |
| O ícone da bandeja não aparece              | Confirme que `libayatana-appindicator` está instalado e que o ambiente desktop fornece um host SNI/AppIndicator.                                                                          |
| O túnel não inicia                          | Verifique o `.conf` do WireGuard, o log do sing-box em `~/.local/share/diver-down` e se a porta `127.0.0.1:19090` já está em uso.                                                         |
| O tráfego do Discord não é roteado          | Use **Abrir Discord** ou **Abrir Equibop** depois de conectar e confirme que o nome do processo é reconhecido. Consulte a seção de diagnósticos.                                          |
| Steam ou outro aplicativo parece usar a TUN | Verifique as regras de processo selecionadas e o log do sing-box. O tráfego não selecionado sai por `direct`; no Linux, `stack=system` pode expor pacotes na TUN durante a classificação. |
| O AppImage não consegue elevar              | Confirme que o AppImage é executável e que o Polkit está disponível. O aplicativo prepara o helper fora do mount do AppImage antes de chamar `pkexec`.                                    |
| O instalador Windows é bloqueado            | O executável não possui assinatura de código; revise o aviso do SmartScreen e use o artefato oficial da release.                                                                          |

## Compilação a partir do código

É necessária uma toolchain Rust estável atualizada e as bibliotecas nativas GTK, X11 e Wayland exigidas pelo `eframe`, `tray-icon` e pelo seletor de arquivos. No Debian ou Ubuntu:

```sh
sudo apt install libgtk-3-dev libayatana-appindicator3-dev libxcb1-dev libxkbcommon-dev
cargo build --release --locked
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
```

A compilação no Windows exige o target Rust do Windows. O Inno Setup só é necessário para gerar o instalador. O Flake do repositório fornece um ambiente de desenvolvimento Nix adicional.

## Estrutura do projeto

```text
assets/
  Banner.jpg              Banner dos READMEs
  icon.ico                Ícone Windows em múltiplas resoluções
flake.nix                 Pacote e shell de desenvolvimento Nix Flake
src/
  main.rs                 Ponto de entrada, modo helper e inicialização da GUI
  config.rs               Leitura WireGuard e geração da configuração sing-box
  profiles.rs             Gerenciamento de perfis VPN salvos
  tunnel.rs               Ciclo de vida e monitor de saúde do túnel
  singbox.rs              Download, verificação e supervisão do processo
  gui/
    mod.rs                Aplicação eframe principal e diagnósticos
    state.rs              Estado da aplicação e textura do ícone
    telemetry.rs          Telemetria TUN, processos, endpoint e latência
    theme.rs              Cores e configuração visual do egui
    tray.rs               Ícone, thread de eventos e ações da bandeja
    workers.rs            Workers de instalação e perfis
    diagnostics.rs        Coleta e exportação de logs
    widgets/
      mod.rs              Exportação dos módulos de widgets
      config.rs            Controles de perfil e inicialização automática
      exit_modal.rs        Modal de confirmação de saída
      header.rs            Cabeçalho e controles de clientes
      status.rs            Cartões do túnel, métricas e telemetria
      toggle.rs            Widget de alternância personalizado
  platform/
    mod.rs                Abstração multiplataforma
    linux.rs              Helper pkexec, systemd, clientes e rotas
    windows.rs            UAC, ACLs, clientes, tarefas e APIs de rede
packaging/
  linux/                  Arquivo desktop, ícone e script de instalação
  aur/PKGBUILD            Definição do pacote Arch Linux
  appimage/build.sh       Script de geração do AppImage
  windows/diver-down.iss  Script do instalador Inno Setup
```

## Limitações conhecidas

- O roteamento é baseado nos nomes dos processos; todas as instâncias correspondentes de um cliente são selecionadas.
- No Linux, `stack=system` pode fazer tráfego não selecionado aparecer na TUN durante a classificação antes de sair pelo outbound `direct`.
- Uma colisão na porta `127.0.0.1:19090` pode impedir o sing-box de iniciar.
- O executável Windows ainda não possui assinatura de código, portanto o SmartScreen pode exibir um alerta.
- O empacotamento Flatpak ainda não é suportado. Alguns ambientes Snap truncam nomes de processos Linux no limite de 15 caracteres do campo `comm` do kernel.

## Contribuindo

Issues e pull requests são bem-vindos. Alterações que afetem roteamento por processo, APIs de plataforma ou limites de privilégio devem ser testadas em sessões reais de desktop Windows e Linux. Mantenha a documentação sincronizada entre `README.md` e `README.pt-BR.md`.

## Licença

MIT.
