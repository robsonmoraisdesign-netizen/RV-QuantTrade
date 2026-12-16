# RV-QuantTrade 0.3

## Novidades da versão 0.3

Importe também o CSV Spot original da Binance sem cabeçalho (12 campos, ms ou µs). O programa usa OHLCV e normaliza os horários. Um arquivo por ativo. Confira o par e a origem antes de importar. O programa não verifica o checksum de CSV local. O coletor de arquivos mensais verifica o ZIP oficial.

No painel ou em `research arquivo.csv --group 4 --report pesquisa.json`, use grupos de 1, 4 ou 16 velas. Isso agrega também os indicadores, sempre a partir da primeira vela, sem sobreposição. O bloco final incompleto é descartado. Mínimo de 600 barras agregadas. As decisões usam a barra anterior. O drawdown só é medido no fim da operação.

A seleção exige no mínimo 10 operações em validação e resultado positivo também sob custo adicional de 0,05% sobre o valor líquido de saída. A pontuação subtrai metade do drawdown normal do retorno sob estresse. Os coeficientes são experimentais. A suspensão no teste permanece entre janelas. Empates mantêm o primeiro candidato. O relatório informa o primeiro motivo de exclusão de cada limiar. O Brier de referência usa a proporção positiva do treino por janela. Compare apenas previsões sobre as mesmas amostras. O JSON inclui todas as configurações avaliadas e as operações da seleção. O CSV exporta as operações da seleção. O modelo Ridge usa retorno decimal como limiar, os demais usam probabilidade.

O teste histórico usa oito séries mensais independentes, cada uma com seu próprio saldo, sem reinvestimento entre meses. Os pares e meses não representam uma carteira ou teste definitivo. A comparação por hora altera a duração e o número de amostras. Para extrapolar, reserve um período ainda não examinado.


Motor experimental de pesquisa quantitativa e simulação de criptomoedas, com núcleo **Rust** e painel local. **Não acessa contas, não recebe chaves, não envia ordens e não movimenta dinheiro real.** Parâmetros de pesquisa não são recomendações.

## Executar no Windows

1. Em [Actions](https://github.com/robsonmoraisdesign-netizen/RV-QuantTrade/actions), abra a compilação mais recente aprovada e baixe o artefato `rv-quanttrade-windows-latest`.
2. Extraia o ZIP e abra `rv-quanttrade.exe`. O navegador abrirá o painel local (127.0.0.1); mantenha o console aberto. Não é necessário instalar Rust ou Python para usar o executável. O modo Binance usa o curl do sistema e internet.
3. Escolha **Binance** para consultar OHLCV públicos, **CSV** para importar um conjunto local ou **Demo** para dados fictícios.
4. Configure capital, fração, custos e limite de drawdown; execute a pesquisa. A unidade do capital é a moeda de cotação do par (USDT para BTCUSDT), não reais.
5. Compare resultados, veja quatro janelas de teste e exporte o JSON.

O painel não é um serviço hospedado, não faz trading em tempo real e não tem acesso a dados privados. Fechar o console encerra o servidor local.

## CLI

```powershell
.\rv-quanttrade.exe --help
.\rv-quanttrade.exe demo
.\rv-quanttrade.exe research-demo
.\rv-quanttrade.exe research data\btc.csv --capital 100 --fraction 0.10 --report resultado.json
.\rv-quanttrade.exe dashboard
```

`demo` e `backtest` preservam o modelo logístico da 0.1; `research-demo` e `research` executam a comparação walk-forward. **Demo usa exclusivamente dados fictícios.** A opção `--confidence` só se aplica ao modo legado; o walk-forward ajusta os limiares apenas na validação.

### Obter dados
A interface usa o endpoint público Binance Spot via curl e rejeita velas ausentes, duplicadas ou incompletas. Cada pesquisa requer 600–15.000 velas em um único intervalo. O arquivo CSV tem cabeçalho `open_time,open,high,low,close,volume` (milissegundos UTC, sem milhares ou vírgulas decimais).

Também é possível coletar arquivos históricos mensais oficiais com Python 3.10+ (apenas biblioteca padrão):
```sh
python tools/download_archive.py --symbol BTCUSDT --interval 15m --month 2025-01 --output data/btc.csv
cargo run --release --locked -- research data/btc.csv --report resultado.json
```
O script confere SHA-256 publicado pela Binance, mês completo e converte microssegundos para milissegundos quando necessário. O coletor REST Python anterior continua disponível em `tools/fetch_binance.py`. Se a rede bloquear a API, importe um CSV verificado. Nenhum dado sintético é usado como substituição silenciosa.

## Pesquisa walk-forward
- Cinco modelos: regressão logística (probabilidade), ridge (retorno líquido estimado), Random Forest pequena, gradient boosting experimental de árvores rasas e ensemble (média de três probabilidades com filtro de retorno ridge). A implementação de boosting **não** é XGBoost.
- Quatro blocos cronológicos de teste, ocupando a segunda metade dos dados. A janela de treino cresce; cada fold reserva um bloco anterior para validação. O resultado do teste nunca é usado para escolher limiar ou modelo desse mesmo bloco.
- O limiar de cada estratégia e o modelo da seleção global são escolhidos pela pontuação ajustada ao risco na validação, com pelo menos 10 operações, sem violar o limite de drawdown e superando caixa. Se nenhum passar, a política selecionada é caixa.
- Compra simulada na próxima abertura e venda no fechamento da mesma vela, incluindo duas taxas e slippage adverso. Tamanho da posição proporcional ao patrimônio, ordem mínima simulada e suspensão após drawdown.
- Comparação com caixa e estratégia que negocia todo candle, usando as mesmas proteções e custos.
- Métricas: retorno líquido, drawdown, trades, vitórias, precisão e recall dos sinais, Brier das probabilidades quando disponíveis, fator de lucro. Fator de lucro sem perdas aparece como nulo; Brier da seleção pode ser parcial (apenas folds em que o modelo selecionado prevê probabilidade).
- Cada ativo é avaliado em uma carteira independente; não há portfólio multiativos, execução simultânea nem prova de vantagem estatística.

## Parâmetros padrão experimentais
| Parâmetro | Valor |
|---|---:|
| Capital | 100 (moeda de cotação) |
| Fração | 10% |
| Taxa por lado | 0,10% |
| Slippage por lado | 0,05% |
| Ordem mínima | 5 |
| Limite de drawdown | 10% |

## Testes e limitações
GitHub Actions compila Windows e Linux, executa testes unitários, testa o painel por HTTP e roda um workflow de pesquisa histórica em BTCUSDT e ETHUSDT para quatro meses independentes usando os arquivos oficiais. Se a rede dos runners bloquear o download, essa etapa falhará explicitamente. Os dados históricos, taxas e execução simplificada não representam fila de ordens, preenchimentos parciais ou perdas intravela. Nenhuma estratégia é aprovada para uso com dinheiro real.

Próximos passos: reforçar validação em vários meses e regimes, calibração de probabilidades, integração WebSocket, armazenamento e paper trading persistente, portfólio multiativos, filtros reais da corretora e posteriormente Testnet com revisão e aprovação separadas.

Não publique arquivos de dados locais, segredos, chaves ou credenciais neste repositório público.

## Referências
- [Binance Spot REST API](https://github.com/binance/binance-spot-api-docs/blob/master/rest-api.md)
- [Binance Market Data Only](https://github.com/binance/binance-spot-api-docs/blob/master/faqs/market_data_only.md)
- [Binance Public Data](https://github.com/binance/binance-public-data)
