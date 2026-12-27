import 'package:material_ui/material_ui.dart';

import '../l10n/l10n.dart';
import '../src/rust/api/autofill.dart';
import '../theme/theme.dart';
import '../ui/ui.dart';

enum WebCredentialTargetMode { updateExisting, createNew }

String webCredentialErrorText(
  WebCredentialSaveErrorView error, {
  AppLocalizations? l10n,
}) {
  final l = l10n ?? lookupAppLocalizations(const Locale('zh'));
  return switch (error) {
    WebCredentialSaveErrorView.unsupported => l.webCredentialErrUnsupported,
    WebCredentialSaveErrorView.unavailable => l.webCredentialErrUnavailable,
    WebCredentialSaveErrorView.busy => l.webCredentialErrBusy,
    WebCredentialSaveErrorView.denied => l.webCredentialErrDenied,
    WebCredentialSaveErrorView.cancelled => l.webCredentialErrCancelled,
    WebCredentialSaveErrorView.timeout => l.webCredentialErrTimeout,
    WebCredentialSaveErrorView.readOnly => l.webCredentialErrReadOnly,
    WebCredentialSaveErrorView.draftActive => l.webCredentialErrDraftActive,
    WebCredentialSaveErrorView.saveBlocked => l.webCredentialErrSaveBlocked,
    WebCredentialSaveErrorView.invalidCredential => l.webCredentialErrInvalid,
    WebCredentialSaveErrorView.saveFailed => l.webCredentialErrSaveFailed,
    WebCredentialSaveErrorView.readbackUncertain =>
      l.webCredentialErrReadbackUncertain,
  };
}

String webCredentialMatchText(
  WebTotpMatchLevelView level, {
  AppLocalizations? l10n,
}) {
  final l = l10n ?? lookupAppLocalizations(const Locale('zh'));
  return switch (level) {
    WebTotpMatchLevelView.host => l.autofillMatchHost,
    WebTotpMatchLevelView.site => l.autofillMatchSite,
    WebTotpMatchLevelView.manual => l.autofillMatchManual,
  };
}

String webCredentialCapturedKindText(
  WebCredentialCapturedKindView kind, {
  AppLocalizations? l10n,
}) {
  final l = l10n ?? lookupAppLocalizations(const Locale('zh'));
  return switch (kind) {
    WebCredentialCapturedKindView.login => l.webCredentialKindLogin,
    WebCredentialCapturedKindView.signup => l.webCredentialKindSignup,
    WebCredentialCapturedKindView.changePassword =>
      l.webCredentialKindChangePassword,
  };
}

class WebCredentialSourceCard extends StatelessWidget {
  const WebCredentialSourceCard({super.key, required this.view});

  final WebCredentialSaveView view;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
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
                  l10n.webCredentialSourceLabel,
                  view.frameOrigin,
                  valueKey: const Key('workspace-web-credential-origin'),
                ),
              ),
              KStatusChip(
                key: const Key('workspace-web-credential-kind'),
                label: webCredentialCapturedKindText(
                  view.capturedKind,
                  l10n: l10n,
                ),
                tone: KStatusTone.neutral,
                pill: true,
              ),
            ],
          ),
          if (view.crossSiteIframe &&
              view.topOrigin.isNotEmpty &&
              view.topOrigin != view.frameOrigin)
            line(l10n.webCredentialTopOriginLabel, view.topOrigin),
          if (username.isNotEmpty)
            line(
              l10n.webCredentialUsernameLabel,
              username,
              valueKey: const Key('workspace-web-credential-captured-username'),
            ),
          line(
            l10n.webCredentialPasswordLabel,
            l10n.webCredentialPasswordMask(view.passwordLength),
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
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return KSegmentedChoice<WebCredentialTargetMode>(
      key: const Key('workspace-web-credential-mode-toggle'),
      options: {
        WebCredentialTargetMode.updateExisting: l10n.webCredentialModeExisting,
        WebCredentialTargetMode.createNew: l10n.webCredentialModeNew,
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
    final l10n = context.l10n;
    final ui = KUi.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: KSpace.sm,
      children: [
        Text(
          l10n.webCredentialSelectTarget,
          style: ui.style(ui.type.fieldLabel),
        ),
        for (final entry in entries)
          KChoice(
            key: ValueKey('workspace-web-credential-target-${entry.entryId}'),
            label: _entryLabel(l10n, entry),
            selected: targetId == entry.entryId,
            onPressed: busy ? null : () => onSelectExisting(entry.entryId),
          ),
      ],
    );
  }

  String _entryLabel(AppLocalizations l10n, WebCredentialEntryView entry) {
    final details = [
      if (entry.username.trim().isNotEmpty) entry.username.trim(),
      webCredentialMatchText(entry.matchLevel, l10n: l10n),
      if (entry.sameUsername) l10n.webCredentialSameAccount,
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
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: KSpace.md,
      children: [
        KField(
          label: l10n.webCredentialTitleLabel,
          fieldKey: const Key('workspace-web-credential-title'),
          controller: titleController,
          reserveValidationSpace: false,
          enabled: !busy,
          onChanged: (_) => onFieldChanged(),
        ),
        KField(
          label: l10n.webCredentialUsernameLabel,
          fieldKey: const Key('workspace-web-credential-username'),
          controller: usernameController,
          reserveValidationSpace: false,
          enabled: !busy,
          onChanged: (_) => onFieldChanged(),
        ),
        KField(
          label: l10n.webCredentialUrlLabel,
          fieldKey: const Key('workspace-web-credential-url'),
          controller: urlController,
          reserveValidationSpace: false,
          enabled: !busy,
          onChanged: (_) => onFieldChanged(),
        ),
      ],
    );
  }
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
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: KSpace.sm,
      children: [
        if (!crossSiteIframe)
          KNotice(
            key: const Key('workspace-web-credential-target-cross-site-notice'),
            tone: KNoticeTone.warning,
            body: l10n.webCredentialTargetMismatchNotice,
          ),
        KCheckChoice(
          key: const Key('workspace-web-credential-cross-site-confirm'),
          label: l10n.webCredentialCrossSiteConfirm,
          value: value,
          onChanged: busy ? null : onChanged,
        ),
      ],
    );
  }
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
          Expanded(
            child: Text(
              context.l10n.webCredentialSaving,
              style: ui.style(ui.type.body),
            ),
          ),
        ],
      ),
    );
  }
}
