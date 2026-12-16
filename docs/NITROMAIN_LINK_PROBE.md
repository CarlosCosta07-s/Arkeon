# Diagnóstico de link de NitroMain

Este alvo confirma que o símbolo original de entrada de Platinum pode ser resolvido pelo linker host junto às bibliotecas nativas que o Arkeon inclui no diagnóstico.

## Execução

```sh
cargo run --locked -p arkeon --features nitromain-link-probe --bin arkeon-nitromain-link-probe
```

O alvo é executado na CI Windows x64 e Linux x64. Não exige ROM, save, firmware ou dados extraídos.

## O que o alvo faz

- Referencia o endereço do símbolo C `NitroMain`, forçando a inclusão do objeto nativo que o exporta.
- Mantém referências a `GameRuntime::new` e à rotina de reset de globais Platinum para colocar os crates provedores no grafo de link.
- Confere que o endereço resolvido não é nulo e termina.

## O que ele não faz

- Não chama `NitroMain` nem qualquer inicializador do jogo.
- Não cria nem inicia uma sessão `GameRuntime`.
- Não carrega ROM, NitroFS, SaveData ou overlays.
- Não testa ponteiros de função dinâmicos, callbacks instalados em runtime, ABI de cada chamada ou a closure completa de módulos carregados posteriormente.
- Não comprova VBlank, `OS_WaitIrq`, geração de frames, áudio ou tela de título.

Uma falha de link deve ser investigada e corrigida na implementação real do serviço/provedor. Não adicionar stubs que retornem sucesso apenas para fazer este diagnóstico passar.
