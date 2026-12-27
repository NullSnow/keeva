import 'package:material_ui/material_ui.dart';

import '../src/rust/api/autofill.dart';
import '../theme/theme.dart';
import '../ui/ui.dart';

enum WebCredentialTargetMode { updateExisting, createNew }

String webCredentialErrorText(WebCredentialSaveErrorView error) =>
    switch (error) {
      WebCredentialSaveErrorView.unsupported => '当前页面不支持保存登录信息',
      WebCredentialSaveErrorView.unavailable => '自动填充服务暂不可用',
      WebCredentialSaveErrorView.busy => '正在处理其他请求，请稍后重试',
      WebCredentialSaveErrorView.denied => '没有权限保存此登录信息',
      WebCredentialSaveErrorView.cancelled => '已取消保存',
      WebCredentialSaveErrorView.timeout => '请求已超时，请重新提交表单',
      WebCredentialSaveErrorView.readOnly => '密码库为只读，无法保存',
      WebCredentialSaveErrorView.draftActive => '存在未保存的编辑草稿，请先保存或放弃',
      WebCredentialSaveErrorView.saveBlocked => '存在未解决的保存冲突，请先重新加载密码库',
      WebCredentialSaveErrorView.invalidCredential => '捕获的登录信息无效，无法保存',
      WebCredentialSaveErrorView.saveFailed => '保存失败，修改未保存',
      WebCredentialSaveErrorView.readbackUncertain => '无法确认保存结果，请核验或稍后检查密码库',
    };

String webCredentialMatchText(WebTotpMatchLevelView level) => switch (level) {
  WebTotpMatchLevelView.host => '精确匹配',
  WebTotpMatchLevelView.site => '同注册域名',
  WebTotpMatchLevelView.manual => '手动搜索',
};

String webCredentialCapturedKindText(WebCredentialCapturedKindView kind) =>
    switch (kind) {
      WebCredentialCapturedKindView.login => '登录表单',
      WebCredentialCapturedKindView.signup => '注册表单',
      WebCredentialCapturedKindView.changePassword => '修改密码',
    };

class WebCredentialSourceCard extends StatelessWidget {
  const WebCredentialSourceCard({super.key, required this.view});

  final WebCredentialSaveView view;

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    final username = view.prefillUsername.trim();
    Widget line(String label, String value, {Key? valueKey}) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          label,
          style: ui.style(ui.type.caption, color: ui.colors.onSurfaceVariant),
        ),
        Text(value, key: valueKey, style: ui.style(ui.type.body)),
      ],
    );
    return Container(
      key: const Key('workspace-web-credential-source'),
      padding: const EdgeInsets.all(KSpace.md),
      decoration: kCornerDecoration(
        color: ui.colors.container,
        borderRadius: BorderRadius.circular(KRadius.control),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: KSpace.sm,
        children: [
          Row(
            spacing: KSpace.sm,
            children: [
              Expanded(
                child: line(
                  '来源',
                  view.frameOrigin,
                  valueKey: const Key('workspace-web-credential-origin'),
                ),
              ),
              KStatusChip(
                key: const Key('workspace-web-credential-kind'),
                label: webCredentialCapturedKindText(view.capturedKind),
                tone: KStatusTone.neutral,
                pill: true,
              ),
            ],
          ),
          if (view.crossSiteIframe &&
              view.topOrigin.isNotEmpty &&
              view.topOrigin != view.frameOrigin)
            line('顶层页面', view.topOrigin),
          if (username.isNotEmpty)
            line(
              '用户名',
              username,
              valueKey: const Key('workspace-web-credential-captured-username'),
            ),
          line(
            '密码',
            '••••••（${view.passwordLength} 位）',
            valueKey: const Key('workspace-web-credential-password-mask'),
          ),
        ],
      ),
    );
  }
}

class WebCredentialModeToggle extends StatelessWidget {
  const WebCredentialModeToggle({
    super.key,
    required this.createNew,
    required this.busy,
    required this.onChanged,
  });

  final bool createNew;
  final bool busy;
  final ValueChanged<WebCredentialTargetMode> onChanged;

  @override
  Widget build(BuildContext context) =>
      KSegmentedChoice<WebCredentialTargetMode>(
        key: const Key('workspace-web-credential-mode-toggle'),
        options: const {
          WebCredentialTargetMode.updateExisting: '更新已有条目',
          WebCredentialTargetMode.createNew: '新建登录条目',
        },
        optionKeys: const {
          WebCredentialTargetMode.updateExisting: Key(
            'workspace-web-credential-mode-existing',
          ),
          WebCredentialTargetMode.createNew: Key(
            'workspace-web-credential-mode-new',
          ),
        },
        selected: createNew
            ? WebCredentialTargetMode.createNew
            : WebCredentialTargetMode.updateExisting,
        onSelected: busy ? null : onChanged,
      );
}

class WebCredentialEntrySelector extends StatelessWidget {
  const WebCredentialEntrySelector({
    super.key,
    required this.entries,
    required this.targetId,
    required this.busy,
    required this.onSelectExisting,
  });

  final List<WebCredentialEntryView> entries;
  final String? targetId;
  final bool busy;
  final ValueChanged<String> onSelectExisting;

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: KSpace.sm,
      children: [
        Text('选择要更新的条目', style: ui.style(ui.type.fieldLabel)),
        for (final entry in entries)
          KChoice(
            key: ValueKey('workspace-web-credential-target-${entry.entryId}'),
            label: _entryLabel(entry),
            selected: targetId == entry.entryId,
            onPressed: busy ? null : () => onSelectExisting(entry.entryId),
          ),
      ],
    );
  }

  String _entryLabel(WebCredentialEntryView entry) {
    final details = [
      if (entry.username.trim().isNotEmpty) entry.username.trim(),
      webCredentialMatchText(entry.matchLevel),
      if (entry.sameUsername) '相同账号',
    ].join(' · ');
    return '${entry.title}\n$details';
  }
}

class WebCredentialNewLoginFields extends StatelessWidget {
  const WebCredentialNewLoginFields({
    super.key,
    required this.busy,
    required this.titleController,
    required this.usernameController,
    required this.urlController,
    required this.onFieldChanged,
  });

  final bool busy;
  final TextEditingController titleController;
  final TextEditingController usernameController;
  final TextEditingController urlController;
  final VoidCallback onFieldChanged;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: KSpace.md,
    children: [
      KField(
        label: '标题',
        fieldKey: const Key('workspace-web-credential-title'),
        controller: titleController,
        reserveValidationSpace: false,
        enabled: !busy,
        onChanged: (_) => onFieldChanged(),
      ),
      KField(
        label: '用户名',
        fieldKey: const Key('workspace-web-credential-username'),
        controller: usernameController,
        reserveValidationSpace: false,
        enabled: !busy,
        onChanged: (_) => onFieldChanged(),
      ),
      KField(
        label: '网址',
        fieldKey: const Key('workspace-web-credential-url'),
        controller: urlController,
        reserveValidationSpace: false,
        enabled: !busy,
        onChanged: (_) => onFieldChanged(),
      ),
    ],
  );
}

class WebCredentialCrossSiteConfirm extends StatelessWidget {
  const WebCredentialCrossSiteConfirm({
    super.key,
    required this.crossSiteIframe,
    required this.value,
    required this.busy,
    required this.onChanged,
  });

  final bool crossSiteIframe;
  final bool value;
  final bool busy;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: KSpace.sm,
    children: [
      if (!crossSiteIframe)
        const KNotice(
          key: Key('workspace-web-credential-target-cross-site-notice'),
          tone: KNoticeTone.warning,
          body: '所选条目与当前站点不完全匹配，请确认目标条目无误',
        ),
      KCheckChoice(
        key: const Key('workspace-web-credential-cross-site-confirm'),
        label: '确认将此密码写入当前所选条目',
        value: value,
        onChanged: busy ? null : onChanged,
      ),
    ],
  );
}

class WebCredentialStatusText extends StatelessWidget {
  const WebCredentialStatusText(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    return Semantics(
      liveRegion: true,
      child: Text(text, style: ui.style(ui.type.body)),
    );
  }
}

class WebCredentialSavingStatus extends StatelessWidget {
  const WebCredentialSavingStatus({super.key});

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    return Semantics(
      liveRegion: true,
      child: Row(
        spacing: KSpace.sm,
        children: [
          const KSpinner(key: Key('workspace-web-credential-saving-spinner')),
          Expanded(child: Text('正在保存…', style: ui.style(ui.type.body))),
        ],
      ),
    );
  }
}
