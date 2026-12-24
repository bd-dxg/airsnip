# SPDX-License-Identifier: GPL-3.0-only
# 一键发布测试包（GitHub 预发布，ADR 0065）
# 用法：pwsh -File scripts/release-test.ps1 -Issue 313
#       pwsh -File scripts/release-test.ps1 -Suffix issue313 -NoComment
#       pwsh -File scripts/release-test.ps1 -Issue 313 -NoWatch
#
# 做的事：校验工作区干净 → 打 tag v{版本}-{后缀} → 推 tag 触发「发布」工作流 →
#         等 CI 跑完（预发布，不上传 latest.json）→ 跑到对应 issue 下评论打包日 / 到期日。
param(
    [string]$Issue = "",
    [string]$Suffix = "",
    [switch]$NoComment,
    [switch]$NoWatch
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$repo = 'bd-dxg/airsnip'

$Issue = $Issue.TrimStart('#')
if ($Issue -and -not $Suffix) { $Suffix = "issue$Issue" }
if (-not $Suffix) { throw "请用 -Issue <号> 或 -Suffix <后缀> 指定测试包标识" }
if ($Suffix -notmatch '^[0-9A-Za-z._-]+$') { throw "后缀只能含字母数字 . _ -：$Suffix" }
if ($Issue -and -not ($Issue -match '^\d+$')) { throw "issue 号应为数字：$Issue" }

$m = Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1
if (-not $m) { throw "无法从 Cargo.toml 读取版本号" }
$ver = $m.Matches[0].Groups[1].Value
$tag = "v$ver-$Suffix"
# 打包日 / 到期日与 CI 打包时一致（均取推 tag 当天，到期 = 打包日 + 10 天）
$build = (Get-Date).ToString('yyyy-MM-dd')
$expire = (Get-Date).AddDays(10).ToString('yyyy-MM-dd')

$dirty = git status --porcelain
if ($dirty) { throw "工作区有未提交改动，先提交再发测试包（测试包 tag 指向提交 HEAD）" }
if (git rev-parse -q --verify "refs/tags/$tag") { throw "tag $tag 已存在；确实要重发请先 git tag -d $tag 并 git push origin :refs/tags/$tag" }
gh release view $tag -R $repo *> $null
if ($LASTEXITCODE -eq 0) { throw "Release $tag 已存在，换一个后缀" }

Write-Host "版本：$ver　测试包：$Suffix　tag：$tag"
git tag $tag
if ($LASTEXITCODE -ne 0) { throw "创建 tag 失败" }
git push origin $tag
if ($LASTEXITCODE -ne 0) { throw "推送 tag 失败" }

# 找刚触发的「发布」工作流 run（tag 推送的 run 的 headBranch 为 tag 名）
$runId = $null
for ($i = 0; $i -lt 24; $i++) {
    $json = gh run list -R $repo -w release.yml --limit 20 --json databaseId,headBranch,status,conclusion 2>$null
    if ($LASTEXITCODE -eq 0 -and $json) {
        $run = ($json | ConvertFrom-Json) | Where-Object { $_.headBranch -eq $tag } | Select-Object -First 1
        if ($run) { $runId = $run.databaseId; break }
    }
    Start-Sleep -Seconds 5
}
if (-not $runId) {
    throw "未看到 tag $tag 触发的「发布」工作流 run，稍后用 gh run list -R $repo -w release.yml 查看"
}
Write-Host "工作流 run：https://github.com/$repo/actions/runs/$runId"

# 不等待时 CI 尚未跑完，Release 可能还不存在：不评论、也不声称已发布。
if ($NoWatch) {
    Write-Host "已触发 CI（-NoWatch，未等待）：https://github.com/$repo/actions/runs/$runId"
    Write-Host "测试包 $Suffix：打包 $build，到期 $expire"
    Write-Host "CI 完成后看：gh release view $tag -R $repo（issue 评论请手动发）"
    return
}

Write-Host "等待 CI 完成（预发布，不上传 latest.json）..."
gh run watch $runId -R $repo --exit-status --interval 10
if ($LASTEXITCODE -ne 0) {
    throw "CI 未通过，查看：https://github.com/$repo/actions/runs/$runId"
}

$releaseUrl = "https://github.com/$repo/releases/tag/$tag"
$zipName = "airsnip-v$ver-win-x64-$Suffix.zip"
$zipUrl = "https://github.com/$repo/releases/download/$tag/$zipName"

if ($Issue -and -not $NoComment) {
    $body = Join-Path ([IO.Path]::GetTempPath()) "airsnip-test-$Suffix.md"
    @(
        "测试包已发布：[AirSnip $tag]($releaseUrl)"
        ''
        "- 下载：$zipUrl"
        "- 打包日：$build"
        "- 到期日：$expire（到期后启动会弹窗提示并退出）"
        ''
        '这是预发布版本，不会收到正式版的自动更新；验证完请换回正式版：https://github.com/bd-dxg/airsnip/releases/latest'
    ) | Set-Content -Encoding utf8 $body
    gh issue comment $Issue -R $repo -F $body
    Remove-Item $body -ErrorAction SilentlyContinue
    if ($LASTEXITCODE -ne 0) { throw "在 issue #$Issue 评论失败（Release 已发布，可手动补评论）" }
    Write-Host "已在 issue #$Issue 评论下载地址与到期日"
}

Write-Host ""
Write-Host "测试包已发布（预发布）：$releaseUrl"
Write-Host "下载：$zipUrl"
Write-Host "测试包 $Suffix：打包 $build，到期 $expire"
