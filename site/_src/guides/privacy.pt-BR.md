# Política de privacidade

Esta é uma versão resumida em português. A completa, e a que vale, é a [versão em inglês](/privacy/), que descreve cada conexão.

## Em resumo

- Não há conta do Zenith, análise de uso nem anúncios.
- Seus dados ficam no seu computador. Só duas coisas vão para um servidor do autor: um relatório depois de uma falha ou travamento e uma contagem de instalações, uma vez por versão. Os dois vêm ligados e um único botão desliga ambos.
- O Zenith se conecta ao YouTube Music, às fontes de letras e ao GitHub. O resto só acontece se você ligar ou usar.

## O que fica no seu computador

Configurações, favoritos, histórico, downloads, capas e letras salvas, plugins e um registro de até 2 MB. O registro não tem cookies, tokens, e-mails nem seu nome de usuário. Em uma sessão privada ele não é gravado no disco.

Depois do login no Google, os cookies da sessão ficam em um arquivo criptografado com sua conta do Windows, as Chaves do macOS, o GNOME Keyring ou o KWallet. No Linux sem um chaveiro o arquivo não é criptografado, e as configurações avisam. Os cookies só são enviados ao Google e ao YouTube.

Para apagar tudo, saia da conta e exclua as pastas do Zenith. Os caminhos estão na [versão em inglês](/privacy/#data-on-your-computer).

## O que o Zenith envia sem você ligar nada

- YouTube Music e Google: suas solicitações e, se você entrou na conta, seus cookies do Google. O YouTube pede um token antes de tocar, então o Zenith abre um player vazio do YouTube em uma janela oculta. Essa página não recebe seus cookies de login.
- Fontes de letras: título, artista e duração da música. YouTube Music e Unison recebem também o identificador do YouTube. Cada fonte tem seu botão.
- GitHub: busca e download de atualizações e de correções para o YouTube. Se o GitHub não responde, o Zenith pergunta ao zenithplayer.me.

## O que só acontece quando você usa

- Serviços conectados, como Last.fm, ListenBrainz, Spotify, Discord ou seu próprio servidor de música, recebem o que você ouve ou pede.
- Colar um link na busca ou importar uma playlist é uma solicitação ao serviço de onde vem o link. O reconhecimento de músicas envia uma impressão digital do áudio ao Shazam, não a gravação.
- A sala de escuta, o controle pela internet e a biblioteca compartilhada passam criptografados pelo ntfy.sh ou pelo seu servidor, que vê o endereço IP, mas não o conteúdo.
- Uma caixa de som ou TV recebe o endereço do áudio, o título e a capa.
- A tradução de letras envia os versos ao Google Tradutor.
- Letras enviadas a bases públicas e comentários no YouTube ficam visíveis para todos.
- O karaokê e os outros recursos com microfone funcionam no seu computador. Não gravam nem enviam nada.

Cada serviço tem sua própria política de privacidade. A [lista completa de conexões](/privacy/#network-connections) está em inglês.

## Relatórios de falhas e contagem de instalações

Se o Zenith falhar ou travar por mais de 10 segundos, ele envia na próxima abertura um relatório para crash.zenithplayer.me, um pequeno servidor mantido por tonieninja. Dá para desligar no instalador do Windows, na primeira tela ou nas configurações. Uma sessão privada nunca envia relatório.

- O relatório tem a versão do Zenith e do sistema, o tipo de processador, as placas de vídeo, o ponto do código que falhou, os plugins ligados e as últimas 80 linhas do registro, sem caminhos, links, e-mails, cookies nem identificadores de músicas. Às vezes inclui um despejo de memória da thread que falhou, do qual tudo é apagado, menos os endereços de código.
- A contagem de instalações tem a versão do Zenith e do sistema, o tipo de processador e se foi instalação nova ou atualização. Não há nenhum identificador.
- O servidor não registra endereços IP. Os relatórios são apagados após 30 dias, servem só para corrigir erros e não são vendidos nem compartilhados.

A base legal é o interesse legítimo em manter o app funcionando (art. 6(1)(f) do GDPR; no Brasil, art. 7º, IX, da LGPD). Nada em um relatório aponta para você, então não dá para encontrar nem apagar um relatório específico a pedido.

## Site e extensão do navegador

O zenithplayer.me não tem cookies nem análise de uso e não carrega nada de outros sites. A única exceção é a página do controle pela internet. O site fica no GitHub Pages, e o GitHub guarda registros do servidor com endereços IP.

A extensão Open in Zenith só funciona em páginas do YouTube e não envia nada pela rede.

## Contato

privacy@zenithplayer.me (tonieninja). Você também pode reclamar à autoridade de proteção de dados do seu país, no Brasil a ANPD.
