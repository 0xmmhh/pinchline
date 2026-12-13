# Pinchline installer for Windows (T-177, T-184).
#   irm https://github.com/0xmmhh/pinchline/releases/latest/download/install.ps1 | iex
#
# Checks for git and the GitHub CLI (gh) first. If one is missing it finds a
# package manager (winget, Scoop or Chocolatey), shows the exact command it
# would run and asks before running it. Then it downloads Pinchline, checks it
# against SHA256SUMS and unpacks pinchline.exe into %LOCALAPPDATA%\Programs\Pinchline.
# No shortcut and no PATH change yet. Nothing changes before you answer "y".
#
# Set before running (in the same window):
#   $env:PINCHLINE_YES = '1'       answer yes to every question
#   $env:PINCHLINE_NO_DEPS = '1'   skip the git / gh check
# For tests and forks: PINCHLINE_REPO, PINCHLINE_VERSION, PINCHLINE_BASE_URL, PINCHLINE_INSTALL_DIR.
# scripts\install-demo.ps1 plays this very script against a pretend system.
#
# The file is plain ASCII on purpose: `irm | iex` reads it in the console's
# encoding. Nothing here calls `exit`, which would close your window.

# ---------------------------------------------------------------------------
# The system, behind small functions: install-demo.ps1 replaces them to play
# the installer without touching anything.
# ---------------------------------------------------------------------------

function Sys-OsVer { return [Environment]::OSVersion.Version.ToString() }
function Sys-Arch { return $env:PROCESSOR_ARCHITECTURE }
function Sys-Tty { return ([Environment]::UserInteractive -and -not [Console]::IsInputRedirected) }
function Sys-Has([string]$Name) { return [bool](Get-Command $Name -ErrorAction SilentlyContinue) }
function Sys-Ver([string]$Name) {
    $ErrorActionPreference = 'Continue'
    $line = (& $Name --version 2>$null | Select-Object -First 1)
    if ($line) { return (($line -split ' ')[2]) }
    return ''
}
function Sys-Pm {
    foreach ($pm in 'winget', 'scoop', 'choco') {
        if (Sys-Has $pm) { return $pm }
    }
    return ''
}
function Sys-Run([string]$Command) {
    $ErrorActionPreference = 'Continue'
    $global:LASTEXITCODE = 0
    Invoke-Expression $Command | Out-Host
    return $global:LASTEXITCODE
}
function Sys-RunTty([string]$Command) { return (Sys-Run $Command) }
function Sys-GhSignedIn {
    $ErrorActionPreference = 'Continue'
    & gh auth status *> $null
    return ($LASTEXITCODE -eq 0)
}
# A new git or gh is on the PATH in the registry, not yet in this window.
function Sys-RefreshPath {
    $machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    $user = [Environment]::GetEnvironmentVariable('Path', 'User')
    $env:Path = (@($machine, $user) | Where-Object { $_ }) -join ';'
}
function Sys-Fetch([string]$Url, [string]$File) {
    $ProgressPreference = 'SilentlyContinue'
    Invoke-WebRequest $Url -OutFile $File -UseBasicParsing
}
function Sys-Sha256([string]$File) { return (Get-FileHash $File -Algorithm SHA256).Hash }
function Sys-Install([string]$Zip, [string]$Dir) {
    # A running Pinchline keeps pinchline.exe locked.
    Get-Process pinchline -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -like "$Dir*" } | Stop-Process -Force
    New-Item -ItemType Directory -Force $Dir | Out-Null
    Expand-Archive $Zip -DestinationPath $Dir -Force
    # Downloaded files carry the web mark; drop it so SmartScreen asks once at most.
    Unblock-File (Join-Path $Dir 'pinchline.exe')
}

# ---------------------------------------------------------------------------
# What the user sees
# ---------------------------------------------------------------------------

function Rv-Init {
    $modern = ($PSVersionTable.PSVersion.Major -ge 7) -or [bool]$env:WT_SESSION
    if ($modern) {
        $script:RvT = @{
            ok = [string][char]0x2713; bad = [string][char]0x2717; warn = '!'
            info = [string][char]0x2022; ask = '?'
            tl = [string][char]0x256D; tr = [string][char]0x256E
            bl = [string][char]0x2570; br = [string][char]0x256F
            h = [string][char]0x2500; v = [string][char]0x2502
        }
    } else {
        $script:RvT = @{
            ok = '+'; bad = 'x'; warn = '!'; info = '*'; ask = '?'
            tl = '+'; tr = '+'; bl = '+'; br = '+'; h = '-'; v = '|'
        }
    }
}

function Rv-Blank { Write-Host '' }
function Rv-Say([string]$Text) { Write-Host ('  ' + $Text) }
function Rv-Section([string]$Text) { Rv-Blank; Write-Host ('  ' + $Text) -ForegroundColor White }
function Rv-Mark([string]$Sym, [string]$Color, [string]$Text) {
    Write-Host '  ' -NoNewline
    Write-Host $Sym -ForegroundColor $Color -NoNewline
    Write-Host (' ' + $Text)
}
function Rv-Ok([string]$Text) { Rv-Mark $script:RvT.ok 'Green' $Text }
function Rv-Bad([string]$Text) { Rv-Mark $script:RvT.bad 'Red' $Text }
function Rv-Warn([string]$Text) { Rv-Mark $script:RvT.warn 'Yellow' $Text }
function Rv-Note([string]$Text) {
    Write-Host ('  ' + $script:RvT.info + ' ' + $Text) -ForegroundColor DarkGray
}

function Rv-BoxRow([string]$Text) {
    Write-Host ('  ' + $script:RvT.v + ' ' + $Text.PadRight(48) + ' ' + $script:RvT.v) -ForegroundColor DarkGray
}

function Rv-Banner {
    $line = $script:RvT.h * 50
    Rv-Blank
    Write-Host ('  ' + $script:RvT.tl + $line + $script:RvT.tr) -ForegroundColor DarkGray
    Rv-BoxRow 'Pinchline'
    Rv-BoxRow 'Review GitHub pull requests with the keyboard'
    Write-Host ('  ' + $script:RvT.bl + $line + $script:RvT.br) -ForegroundColor DarkGray
}

# Each command, as it will be typed.
function Rv-ShowCmd([string[]]$Commands) {
    Rv-Blank
    if ($script:RvInteractive -or $script:RvYes) {
        Rv-Say 'This will run on your computer:'
    } else {
        Rv-Say 'This would install it:'
    }
    Rv-Blank
    foreach ($c in $Commands) {
        Write-Host '      $ ' -ForegroundColor DarkGray -NoNewline
        Write-Host $c -ForegroundColor Cyan
    }
    Rv-Blank
}

function Rv-Ask([string]$Question, [string]$Default) {
    if ($script:RvYes) {
        Write-Host ('  ? ' + $Question + ' [yes, PINCHLINE_YES]') -ForegroundColor Cyan
        return $true
    }
    if (-not $script:RvInteractive) { return $false }
    $hint = '[y/N]'
    if ($Default -eq 'y') { $hint = '[Y/n]' }
    while ($true) {
        $a = Read-Host ('  ? ' + $Question + ' ' + $hint)
        if ([string]::IsNullOrWhiteSpace($a)) { $a = $Default }
        $a = $a.Trim().ToLower()
        if ($a -eq 'y' -or $a -eq 'yes') { return $true }
        if ($a -eq 'n' -or $a -eq 'no') { return $false }
        Rv-Say 'Please answer y or n.'
    }
}

# Rv-Choose 'Question' @('r=Run it again', 'c=Continue') -> the key. With
# PINCHLINE_YES a failed step quits; with no terminal it carries on.
function Rv-Choose([string]$Question, [string[]]$Options) {
    $keys = @($Options | ForEach-Object { $_.Substring(0, 1) })
    if ($script:RvYes) { return 'q' }
    if (-not $script:RvInteractive) { return 'c' }
    Rv-Blank
    Rv-Say $Question
    foreach ($o in $Options) {
        Write-Host ('      ' + $o.Substring(0, 1)) -ForegroundColor White -NoNewline
        Write-Host ('  ' + $o.Substring(2))
    }
    while ($true) {
        $a = Read-Host ('  ? Your choice [' + $keys[0] + ']')
        if ([string]::IsNullOrWhiteSpace($a)) { $a = $keys[0] }
        $k = $a.Trim().Substring(0, 1).ToLower()
        if ($keys -contains $k) { return $k }
        Rv-Say ('Please type one of: ' + ($keys -join ''))
    }
}

function Rv-Stop {
    Rv-Blank
    Rv-Say 'Stopped here. You can run the installer again any time.'
    throw 'PINCHLINE_STOP'
}

function Rv-Fail([string]$Text, [string]$Hint) {
    Rv-Blank
    Rv-Bad $Text
    if ($Hint) { Rv-Say ('  ' + $Hint) }
    Rv-Blank
    throw 'PINCHLINE_STOP'
}

# ---------------------------------------------------------------------------
# Steps
# ---------------------------------------------------------------------------

function Rv-Report {
    if (Sys-Has 'git') { Rv-Ok ('git  ' + (Sys-Ver 'git')) } else { Rv-Bad 'git  not found' }
    if (Sys-Has 'gh') {
        Rv-Ok ('gh   ' + (Sys-Ver 'gh'))
    } else {
        Write-Host '  ' -NoNewline
        Write-Host $script:RvT.bad -ForegroundColor Red -NoNewline
        Write-Host ' gh   not found   ' -NoNewline
        Write-Host 'the GitHub CLI: Pinchline reads GitHub through it' -ForegroundColor DarkGray
    }
}

function Rv-DepCommand([string]$Pm, [string]$What) {
    if ($Pm -eq 'winget') {
        $id = 'Git.Git'
        if ($What -eq 'gh') { $id = 'GitHub.cli' }
        return ('winget install --id ' + $id + ' -e --source winget --accept-source-agreements --accept-package-agreements')
    }
    if ($Pm -eq 'scoop') { return ('scoop install ' + $What) }
    return ('choco install ' + $What + ' -y')
}

# Rv-RunStep 'command' -> $true done, $false skipped after a failure
function Rv-RunStep([string]$Command) {
    while ($true) {
        Rv-Blank
        Rv-Note ('Running: ' + $Command)
        $code = Sys-Run $Command
        # winget says 0x8A15002B when the package is already there and current.
        if ($code -eq 0 -or $code -eq -1978335189) {
            Rv-Ok 'Finished'
            return $true
        }
        Rv-Blank
        Rv-Bad ('That command failed (exit code ' + $code + ').')
        $pick = Rv-Choose 'What would you like to do?' @(
            'r=Run it again',
            'c=Continue without it',
            'q=Quit the installer')
        if ($pick -eq 'r') { continue }
        if ($pick -eq 'c') { return $false }
        Rv-Stop
    }
}

function Rv-FinishDeps([bool]$Ran) {
    if ($Ran) {
        Sys-RefreshPath
        Rv-Section 'Checking again'
        Rv-Report
    }
    if (-not (Sys-Has 'git') -or -not (Sys-Has 'gh')) {
        Rv-Blank
        Rv-Warn 'Without gh, Pinchline works for local repositories but not for GitHub'
        Rv-Say '  pull requests (https://cli.github.com). Everything needs git.'
        if ($Ran) {
            Rv-Say '  If you just installed it, open a new PowerShell window and run this again:'
            Rv-Say '  Windows adds new programs to the PATH of windows opened afterwards.'
        }
    }
}

function Rv-StepDeps {
    Rv-Section 'Checking what Pinchline needs'
    $needGit = -not (Sys-Has 'git')
    $needGh = -not (Sys-Has 'gh')
    Rv-Report
    if (-not $needGit -and -not $needGh) { return }

    Rv-Blank
    if ($needGit -and $needGh) { Rv-Say 'Missing: git and gh.' }
    elseif ($needGit) { Rv-Say 'Missing: git.' }
    else { Rv-Say 'Missing: gh.' }

    $pm = Sys-Pm
    if ($pm -eq '') {
        Rv-Warn 'No package manager found (looked for winget, Scoop and Chocolatey).'
        Rv-Say 'winget comes with Windows 10 and 11 as "App Installer": https://aka.ms/getwinget'
        Rv-Blank
        Rv-Say 'Or install by hand, then run this installer again:'
        if ($needGit) { Rv-Say '  git  https://git-scm.com/download/win' }
        if ($needGh) { Rv-Say '  gh   https://cli.github.com' }
        Rv-FinishDeps $false
        return
    }
    Rv-Ok ('Package manager: ' + $pm)

    $cmds = @()
    if ($needGit) { $cmds += (Rv-DepCommand $pm 'git') }
    if ($needGh) { $cmds += (Rv-DepCommand $pm 'gh') }
    Rv-ShowCmd $cmds
    if ($pm -eq 'winget' -and $needGit) {
        Rv-Note 'Windows may ask for permission (a UAC window) to install git.'
    }
    if ($pm -eq 'choco') {
        Rv-Note 'Chocolatey needs a PowerShell window opened as administrator.'
    }
    $q = 'Run it now?'
    if ($cmds.Count -gt 1) { $q = 'Run these ' + $cmds.Count + ' commands now?' }
    if (Rv-Ask $q 'y') {
        foreach ($c in $cmds) { [void](Rv-RunStep $c) }
        Rv-FinishDeps $true
    } else {
        Rv-Blank
        if ($script:RvInteractive) {
            Rv-Say 'Skipped. To do it yourself later:'
        } else {
            Rv-Say 'Not asked (no terminal to answer on; PINCHLINE_YES=1 runs it). To do it yourself:'
        }
        Rv-Blank
        foreach ($c in $cmds) {
            Write-Host '      $ ' -ForegroundColor DarkGray -NoNewline
            Write-Host $c
        }
        Rv-FinishDeps $false
    }
}

function Rv-StepLogin {
    if (-not (Sys-Has 'gh')) { return }
    Rv-Section 'GitHub sign-in'
    if (Sys-GhSignedIn) {
        Rv-Ok 'gh is signed in to github.com'
        return
    }
    Rv-Warn 'gh is not signed in to github.com.'
    Rv-Say 'Pinchline reads your pull requests through gh, so it needs you signed in.'
    Rv-ShowCmd @('gh auth login')
    Rv-Note 'It asks a few questions and opens your browser. Pinchline never sees the token.'
    if (Rv-Ask 'Sign in now?' 'y') {
        $code = Sys-RunTty 'gh auth login'
        if ($code -eq 0) {
            Rv-Ok 'Signed in'
        } else {
            Rv-Warn 'Sign-in did not finish. Run  gh auth login  when you are ready.'
        }
    } else {
        Rv-Say 'Later: run  gh auth login  (Pinchline also reminds you on its first start).'
    }
}

function Rv-StepInstall {
    $zip = 'Pinchline-windows-x86_64.zip'
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('pinchline-install-' + [guid]::NewGuid())
    New-Item -ItemType Directory -Force $tmp | Out-Null
    $script:RvTmp = $tmp

    Rv-Section ('Installing Pinchline ' + $script:RvVersion)
    Rv-Note ('From ' + $script:RvBase)
    try {
        Sys-Fetch ($script:RvBase + '/' + $zip) (Join-Path $tmp $zip)
    } catch {
        Rv-Fail ('Could not download ' + $zip + '.') ('Check your connection, or the releases page: https://github.com/' + $script:RvRepo + '/releases')
    }
    Rv-Ok ('Downloaded ' + $zip)
    try {
        Sys-Fetch ($script:RvBase + '/SHA256SUMS') (Join-Path $tmp 'SHA256SUMS')
    } catch {
        Rv-Fail 'Could not download SHA256SUMS.' 'Nothing was installed.'
    }

    $want = (Get-Content (Join-Path $tmp 'SHA256SUMS') |
        Where-Object { $_ -match ('\s\*?' + [regex]::Escape($zip) + '$') } |
        ForEach-Object { ($_ -split '\s+')[0] }) | Select-Object -First 1
    if (-not $want) { Rv-Fail ($zip + ' is not in SHA256SUMS.') 'Nothing was installed.' }
    $got = Sys-Sha256 (Join-Path $tmp $zip)
    if ($got -ne $want.ToUpper()) {
        Rv-Fail ('The checksum of ' + $zip + ' does not match SHA256SUMS.') 'The file may be damaged or replaced. Nothing was installed.'
    }
    Rv-Ok ('Checksum matches SHA256SUMS (' + $got.Substring(0, 12).ToLower() + '...)')

    Sys-Install (Join-Path $tmp $zip) $script:RvDir
    Rv-Ok ('Installed ' + (Join-Path $script:RvDir 'pinchline.exe'))
}

function Rv-Finish {
    Rv-Section 'Done'
    Rv-Say ('Start Pinchline:  & ''' + (Join-Path $script:RvDir 'pinchline.exe') + '''')
    Rv-Say 'The first time, SmartScreen may warn: choose More info, then Run anyway.'
    Rv-Say 'On its first start Pinchline checks GitHub sign-in and your AI agent (optional).'
    Rv-Blank
}

function Rv-Main {
    $ErrorActionPreference = 'Stop'
    Rv-Init
    $script:RvTmp = $null
    $script:RvRepo = '0xmmhh/pinchline'
    if ($env:PINCHLINE_REPO) { $script:RvRepo = $env:PINCHLINE_REPO }
    # The release workflow writes the tag here, since /latest skips prereleases.
    $version = if ($env:PINCHLINE_VERSION) { $env:PINCHLINE_VERSION } else { 'latest' }
    $release = if ($version -eq 'latest') { 'latest/download' } else { "download/$version" }
    $script:RvVersion = $version
    $script:RvBase = if ($env:PINCHLINE_BASE_URL) { $env:PINCHLINE_BASE_URL } else { "https://github.com/$($script:RvRepo)/releases/$release" }
    $script:RvDir = if ($env:PINCHLINE_INSTALL_DIR) { $env:PINCHLINE_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\Pinchline' }
    $script:RvYes = ($env:PINCHLINE_YES -eq '1')
    $script:RvInteractive = Sys-Tty

    try {
        Rv-Banner
        Rv-Blank
        Rv-Say ('Version  ' + $script:RvVersion)
        Rv-Say ('System   Windows ' + (Sys-OsVer) + ' (' + (Sys-Arch) + ')')
        if ($script:RvYes) { Rv-Say 'Mode     PINCHLINE_YES: no questions' }
        elseif ($script:RvInteractive) { Rv-Say 'Mode     asks before it changes anything' }
        else { Rv-Say 'Mode     no terminal to ask on: it will not install git or gh' }
        if ((Sys-Arch) -ne 'AMD64') {
            Rv-Warn ('Pinchline is built for x64; on ' + (Sys-Arch) + ' it runs under emulation.')
        }

        if ($env:PINCHLINE_NO_DEPS -ne '1') { Rv-StepDeps }
        Rv-StepLogin
        Rv-StepInstall
        Rv-Finish
    } catch {
        if ($_.Exception.Message -ne 'PINCHLINE_STOP') {
            Rv-Blank
            Rv-Bad ('Unexpected error: ' + $_.Exception.Message)
            Rv-Blank
        }
    } finally {
        if ($script:RvTmp) { Remove-Item -Recurse -Force $script:RvTmp -ErrorAction SilentlyContinue }
    }
}

if ($env:PINCHLINE_LIB -ne '1') { Rv-Main }
