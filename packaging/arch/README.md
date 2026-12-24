# Pacotes Arch / AUR do BigPDFEditor

Um pacote só (o nome de exibição é BigPDFEditor; o binário e o pacote
seguem `bigpdfeditor` minúsculo):

- **`bigpdfeditor`** (nesta pasta): baixa o tarball binário pronto do
  GitHub Release — compilado no GitHub pelo workflow de lançamento —
  e instala sem compilar nada na sua máquina (x86_64). Sha256
  gravado pelo workflow. **Publicado no AUR automaticamente** a
  cada lançamento. O motor PDFium (`libpdfium.so`, ~8,0 MB,
  BSD-3-Clause) vem embutido no tarball e é instalado em
  `/usr/lib/bigpdfeditor/` — não há pacote dele nos repositórios
  oficiais do Arch, e o `poppler-glib` não é mais dependência.
  Instalado, o conjunto fica em ~11 MB; dependências `gtk4`,
  `libadwaita` e `adwaita-fonts` (a fonte da interface; sem ela o
  Pango avisa que `AdwaitaSans-Regular` não foi encontrada).

Instalação:

```sh
yay -S bigpdfeditor    # binário pronto, sem compilar (ou paru)
```

Quem preferir compilar do fonte faz pelo clone do repositório
(`cargo build --release --locked --bin bigpdfeditor`), sem pacote.

## Publicação automática no AUR

O workflow **Lançamento** (Actions → Lançamento → Run workflow)
compila o binário no GitHub, anexa o tarball
`bigpdfeditor-<versão>-linux-x86_64.tar.gz` e o `.sha256` dele ao
GitHub Release, grava o sha256 do tarball binário no
PKGBUILD/`.SRCINFO` e termina publicando o pacote no AUR: clona
`ssh://aur@aur.archlinux.org/bigpdfeditor.git`, copia o `PKGBUILD` e
o `.SRCINFO` já atualizados, commita e dá push. Se o pacote ainda
não existir, esse primeiro push o cria. Se nada mudou, o passo
termina sem erro. A lógica fica em `scripts/publish-aur.sh`, e a
host key do AUR é conferida contra a impressão oficial antes de
conectar.

### Preparo único (uma vez só)

1. Crie sua conta no AUR: https://aur.archlinux.org/register
2. Gere um par de chaves SSH **dedicado** só para o AUR, na sua
   máquina, sem senha (o workflow não digita senha):

   ```sh
   ssh-keygen -t ed25519 -f ~/.ssh/aur_bigpdfeditor -N ""
   ```

3. Na conta do AUR (My Account → SSH Public Key), cole o conteúdo
   da chave **pública**: `cat ~/.ssh/aur_bigpdfeditor.pub`
4. No GitHub, no repositório `bigpdfeditor`: Settings → Secrets and
   variables → Actions → New repository secret, nome
   **`AUR_SSH_PRIVATE_KEY`**, valor = conteúdo inteiro da chave
   **privada** `~/.ssh/aur_bigpdfeditor`.

Quem já tem a chave do BigPDFView cadastrada na conta do AUR pode
reaproveitar a mesma: basta cadastrar o mesmo valor no segredo
`AUR_SSH_PRIVATE_KEY` deste repositório. A chave privada vai só nesse
segredo do GitHub: nunca cole em chat, issue ou arquivo do
repositório. Sem o segredo configurado, o lançamento funciona e o
passo do AUR é pulado com um aviso no log, sem falhar o lançamento.

## Manual (reserva)

Se um dia precisar publicar na mão, com a chave cadastrada na sua
conta do AUR:

```sh
git clone ssh://aur@aur.archlinux.org/bigpdfeditor.git
cd bigpdfeditor
cp ~/caminho/do/repo/packaging/arch/PKGBUILD .
cp ~/caminho/do/repo/packaging/arch/.SRCINFO .
makepkg -si            # confere que instala (sem compilar)
git add PKGBUILD .SRCINFO
git commit -m "bigpdfeditor: atualizacao"
git push
```
