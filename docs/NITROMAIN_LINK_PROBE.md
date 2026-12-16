# Diagnóstico de link do símbolo NitroMain

Este alvo verifica se o símbolo original de entrada de Platinum está disponível no link do host. Ele força a inclusão da unidade que exporta `NitroMain`, sem executar a função.

## Execução

```sh
cargo run --locked -p arkeon --features nitromain-link-probe --bin arkeon-nitromain-link-probe
```

O alvo é executado na CI Windows x64 e Linux x64. Não exige ROM, save, firmware ou dados extraídos.

## Escopo do alvo

- Referencia o endereço do símbolo C `NitroMain` e verifica que ele não é nulo.
- Mantém o teste restrito ao símbolo de entrada e às seções de link necessárias para resolvê-lo.
- Não adiciona roots artificiais para `GameRuntime::new` ou para o reset completo de globais. Esses roots puxam membros adicionais dos arquivos estáticos, inclusive overlays cuja closure ainda não está pronta, e confundem a verificação do entrypoint com o link de toda a aplicação.
- Não chama `NitroMain`, não cria sessão de jogo, não inicializa SaveData, não inicia threads e não abre janela.

## O que este resultado não comprova

Um link bem-sucedido confirma somente que o símbolo de entrada está disponível para o host. Não comprova a closure transitiva de SaveData, áudio, aplicações ou overlays; tampouco comprova VBlank, `OS_WaitIrq`, geração de frames ou tela de título.

A análise separada de relocações alcançáveis a partir de `NitroMain` permanece em `scripts/audit_nitromain_symbols.sh`. Referências ainda sem provider devem ser implementadas com contratos reais e testes; não devem ser escondidas por stubs que retornem sucesso.
