// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'workspace_transfer.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$ImportCommitOutcomeView {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportCommitOutcomeView);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ImportCommitOutcomeView()';
}


}

/// @nodoc
class $ImportCommitOutcomeViewCopyWith<$Res>  {
$ImportCommitOutcomeViewCopyWith(ImportCommitOutcomeView _, $Res Function(ImportCommitOutcomeView) __);
}


/// Adds pattern-matching-related methods to [ImportCommitOutcomeView].
extension ImportCommitOutcomeViewPatterns on ImportCommitOutcomeView {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ImportCommitOutcomeView_Saved value)?  saved,TResult Function( ImportCommitOutcomeView_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ImportCommitOutcomeView_Saved() when saved != null:
return saved(_that);case ImportCommitOutcomeView_Failed() when failed != null:
return failed(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ImportCommitOutcomeView_Saved value)  saved,required TResult Function( ImportCommitOutcomeView_Failed value)  failed,}){
final _that = this;
switch (_that) {
case ImportCommitOutcomeView_Saved():
return saved(_that);case ImportCommitOutcomeView_Failed():
return failed(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ImportCommitOutcomeView_Saved value)?  saved,TResult? Function( ImportCommitOutcomeView_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case ImportCommitOutcomeView_Saved() when saved != null:
return saved(_that);case ImportCommitOutcomeView_Failed() when failed != null:
return failed(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( BigInt importedEntries,  String targetGroupName)?  saved,TResult Function( DraftSaveIssueView issue)?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ImportCommitOutcomeView_Saved() when saved != null:
return saved(_that.importedEntries,_that.targetGroupName);case ImportCommitOutcomeView_Failed() when failed != null:
return failed(_that.issue);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( BigInt importedEntries,  String targetGroupName)  saved,required TResult Function( DraftSaveIssueView issue)  failed,}) {final _that = this;
switch (_that) {
case ImportCommitOutcomeView_Saved():
return saved(_that.importedEntries,_that.targetGroupName);case ImportCommitOutcomeView_Failed():
return failed(_that.issue);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( BigInt importedEntries,  String targetGroupName)?  saved,TResult? Function( DraftSaveIssueView issue)?  failed,}) {final _that = this;
switch (_that) {
case ImportCommitOutcomeView_Saved() when saved != null:
return saved(_that.importedEntries,_that.targetGroupName);case ImportCommitOutcomeView_Failed() when failed != null:
return failed(_that.issue);case _:
  return null;

}
}

}

/// @nodoc


class ImportCommitOutcomeView_Saved extends ImportCommitOutcomeView {
  const ImportCommitOutcomeView_Saved({required this.importedEntries, required this.targetGroupName}): super._();
  

 final  BigInt importedEntries;
 final  String targetGroupName;

/// Create a copy of ImportCommitOutcomeView
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ImportCommitOutcomeView_SavedCopyWith<ImportCommitOutcomeView_Saved> get copyWith => _$ImportCommitOutcomeView_SavedCopyWithImpl<ImportCommitOutcomeView_Saved>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportCommitOutcomeView_Saved&&(identical(other.importedEntries, importedEntries) || other.importedEntries == importedEntries)&&(identical(other.targetGroupName, targetGroupName) || other.targetGroupName == targetGroupName));
}


@override
int get hashCode => Object.hash(runtimeType,importedEntries,targetGroupName);

@override
String toString() {
  return 'ImportCommitOutcomeView.saved(importedEntries: $importedEntries, targetGroupName: $targetGroupName)';
}


}

/// @nodoc
abstract mixin class $ImportCommitOutcomeView_SavedCopyWith<$Res> implements $ImportCommitOutcomeViewCopyWith<$Res> {
  factory $ImportCommitOutcomeView_SavedCopyWith(ImportCommitOutcomeView_Saved value, $Res Function(ImportCommitOutcomeView_Saved) _then) = _$ImportCommitOutcomeView_SavedCopyWithImpl;
@useResult
$Res call({
 BigInt importedEntries, String targetGroupName
});




}
/// @nodoc
class _$ImportCommitOutcomeView_SavedCopyWithImpl<$Res>
    implements $ImportCommitOutcomeView_SavedCopyWith<$Res> {
  _$ImportCommitOutcomeView_SavedCopyWithImpl(this._self, this._then);

  final ImportCommitOutcomeView_Saved _self;
  final $Res Function(ImportCommitOutcomeView_Saved) _then;

/// Create a copy of ImportCommitOutcomeView
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? importedEntries = null,Object? targetGroupName = null,}) {
  return _then(ImportCommitOutcomeView_Saved(
importedEntries: null == importedEntries ? _self.importedEntries : importedEntries // ignore: cast_nullable_to_non_nullable
as BigInt,targetGroupName: null == targetGroupName ? _self.targetGroupName : targetGroupName // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class ImportCommitOutcomeView_Failed extends ImportCommitOutcomeView {
  const ImportCommitOutcomeView_Failed({required this.issue}): super._();
  

 final  DraftSaveIssueView issue;

/// Create a copy of ImportCommitOutcomeView
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ImportCommitOutcomeView_FailedCopyWith<ImportCommitOutcomeView_Failed> get copyWith => _$ImportCommitOutcomeView_FailedCopyWithImpl<ImportCommitOutcomeView_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportCommitOutcomeView_Failed&&(identical(other.issue, issue) || other.issue == issue));
}


@override
int get hashCode => Object.hash(runtimeType,issue);

@override
String toString() {
  return 'ImportCommitOutcomeView.failed(issue: $issue)';
}


}

/// @nodoc
abstract mixin class $ImportCommitOutcomeView_FailedCopyWith<$Res> implements $ImportCommitOutcomeViewCopyWith<$Res> {
  factory $ImportCommitOutcomeView_FailedCopyWith(ImportCommitOutcomeView_Failed value, $Res Function(ImportCommitOutcomeView_Failed) _then) = _$ImportCommitOutcomeView_FailedCopyWithImpl;
@useResult
$Res call({
 DraftSaveIssueView issue
});




}
/// @nodoc
class _$ImportCommitOutcomeView_FailedCopyWithImpl<$Res>
    implements $ImportCommitOutcomeView_FailedCopyWith<$Res> {
  _$ImportCommitOutcomeView_FailedCopyWithImpl(this._self, this._then);

  final ImportCommitOutcomeView_Failed _self;
  final $Res Function(ImportCommitOutcomeView_Failed) _then;

/// Create a copy of ImportCommitOutcomeView
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? issue = null,}) {
  return _then(ImportCommitOutcomeView_Failed(
issue: null == issue ? _self.issue : issue // ignore: cast_nullable_to_non_nullable
as DraftSaveIssueView,
  ));
}


}

/// @nodoc
mixin _$ImportDestinationView {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportDestinationView);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ImportDestinationView()';
}


}

/// @nodoc
class $ImportDestinationViewCopyWith<$Res>  {
$ImportDestinationViewCopyWith(ImportDestinationView _, $Res Function(ImportDestinationView) __);
}


/// Adds pattern-matching-related methods to [ImportDestinationView].
extension ImportDestinationViewPatterns on ImportDestinationView {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ImportDestinationView_NewGroup value)?  newGroup,TResult Function( ImportDestinationView_ExistingHierarchy value)?  existingHierarchy,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ImportDestinationView_NewGroup() when newGroup != null:
return newGroup(_that);case ImportDestinationView_ExistingHierarchy() when existingHierarchy != null:
return existingHierarchy(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ImportDestinationView_NewGroup value)  newGroup,required TResult Function( ImportDestinationView_ExistingHierarchy value)  existingHierarchy,}){
final _that = this;
switch (_that) {
case ImportDestinationView_NewGroup():
return newGroup(_that);case ImportDestinationView_ExistingHierarchy():
return existingHierarchy(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ImportDestinationView_NewGroup value)?  newGroup,TResult? Function( ImportDestinationView_ExistingHierarchy value)?  existingHierarchy,}){
final _that = this;
switch (_that) {
case ImportDestinationView_NewGroup() when newGroup != null:
return newGroup(_that);case ImportDestinationView_ExistingHierarchy() when existingHierarchy != null:
return existingHierarchy(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String name)?  newGroup,TResult Function()?  existingHierarchy,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ImportDestinationView_NewGroup() when newGroup != null:
return newGroup(_that.name);case ImportDestinationView_ExistingHierarchy() when existingHierarchy != null:
return existingHierarchy();case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String name)  newGroup,required TResult Function()  existingHierarchy,}) {final _that = this;
switch (_that) {
case ImportDestinationView_NewGroup():
return newGroup(_that.name);case ImportDestinationView_ExistingHierarchy():
return existingHierarchy();}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String name)?  newGroup,TResult? Function()?  existingHierarchy,}) {final _that = this;
switch (_that) {
case ImportDestinationView_NewGroup() when newGroup != null:
return newGroup(_that.name);case ImportDestinationView_ExistingHierarchy() when existingHierarchy != null:
return existingHierarchy();case _:
  return null;

}
}

}

/// @nodoc


class ImportDestinationView_NewGroup extends ImportDestinationView {
  const ImportDestinationView_NewGroup({required this.name}): super._();
  

 final  String name;

/// Create a copy of ImportDestinationView
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ImportDestinationView_NewGroupCopyWith<ImportDestinationView_NewGroup> get copyWith => _$ImportDestinationView_NewGroupCopyWithImpl<ImportDestinationView_NewGroup>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportDestinationView_NewGroup&&(identical(other.name, name) || other.name == name));
}


@override
int get hashCode => Object.hash(runtimeType,name);

@override
String toString() {
  return 'ImportDestinationView.newGroup(name: $name)';
}


}

/// @nodoc
abstract mixin class $ImportDestinationView_NewGroupCopyWith<$Res> implements $ImportDestinationViewCopyWith<$Res> {
  factory $ImportDestinationView_NewGroupCopyWith(ImportDestinationView_NewGroup value, $Res Function(ImportDestinationView_NewGroup) _then) = _$ImportDestinationView_NewGroupCopyWithImpl;
@useResult
$Res call({
 String name
});




}
/// @nodoc
class _$ImportDestinationView_NewGroupCopyWithImpl<$Res>
    implements $ImportDestinationView_NewGroupCopyWith<$Res> {
  _$ImportDestinationView_NewGroupCopyWithImpl(this._self, this._then);

  final ImportDestinationView_NewGroup _self;
  final $Res Function(ImportDestinationView_NewGroup) _then;

/// Create a copy of ImportDestinationView
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? name = null,}) {
  return _then(ImportDestinationView_NewGroup(
name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class ImportDestinationView_ExistingHierarchy extends ImportDestinationView {
  const ImportDestinationView_ExistingHierarchy(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportDestinationView_ExistingHierarchy);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ImportDestinationView.existingHierarchy()';
}


}




/// @nodoc
mixin _$ImportPhaseView {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportPhaseView);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ImportPhaseView()';
}


}

/// @nodoc
class $ImportPhaseViewCopyWith<$Res>  {
$ImportPhaseViewCopyWith(ImportPhaseView _, $Res Function(ImportPhaseView) __);
}


/// Adds pattern-matching-related methods to [ImportPhaseView].
extension ImportPhaseViewPatterns on ImportPhaseView {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ImportPhaseView_Idle value)?  idle,TResult Function( ImportPhaseView_Choosing value)?  choosing,TResult Function( ImportPhaseView_Reading value)?  reading,TResult Function( ImportPhaseView_Staged value)?  staged,TResult Function( ImportPhaseView_Saving value)?  saving,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ImportPhaseView_Idle() when idle != null:
return idle(_that);case ImportPhaseView_Choosing() when choosing != null:
return choosing(_that);case ImportPhaseView_Reading() when reading != null:
return reading(_that);case ImportPhaseView_Staged() when staged != null:
return staged(_that);case ImportPhaseView_Saving() when saving != null:
return saving(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ImportPhaseView_Idle value)  idle,required TResult Function( ImportPhaseView_Choosing value)  choosing,required TResult Function( ImportPhaseView_Reading value)  reading,required TResult Function( ImportPhaseView_Staged value)  staged,required TResult Function( ImportPhaseView_Saving value)  saving,}){
final _that = this;
switch (_that) {
case ImportPhaseView_Idle():
return idle(_that);case ImportPhaseView_Choosing():
return choosing(_that);case ImportPhaseView_Reading():
return reading(_that);case ImportPhaseView_Staged():
return staged(_that);case ImportPhaseView_Saving():
return saving(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ImportPhaseView_Idle value)?  idle,TResult? Function( ImportPhaseView_Choosing value)?  choosing,TResult? Function( ImportPhaseView_Reading value)?  reading,TResult? Function( ImportPhaseView_Staged value)?  staged,TResult? Function( ImportPhaseView_Saving value)?  saving,}){
final _that = this;
switch (_that) {
case ImportPhaseView_Idle() when idle != null:
return idle(_that);case ImportPhaseView_Choosing() when choosing != null:
return choosing(_that);case ImportPhaseView_Reading() when reading != null:
return reading(_that);case ImportPhaseView_Staged() when staged != null:
return staged(_that);case ImportPhaseView_Saving() when saving != null:
return saving(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  idle,TResult Function()?  choosing,TResult Function()?  reading,TResult Function( ImportPreviewView preview)?  staged,TResult Function()?  saving,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ImportPhaseView_Idle() when idle != null:
return idle();case ImportPhaseView_Choosing() when choosing != null:
return choosing();case ImportPhaseView_Reading() when reading != null:
return reading();case ImportPhaseView_Staged() when staged != null:
return staged(_that.preview);case ImportPhaseView_Saving() when saving != null:
return saving();case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  idle,required TResult Function()  choosing,required TResult Function()  reading,required TResult Function( ImportPreviewView preview)  staged,required TResult Function()  saving,}) {final _that = this;
switch (_that) {
case ImportPhaseView_Idle():
return idle();case ImportPhaseView_Choosing():
return choosing();case ImportPhaseView_Reading():
return reading();case ImportPhaseView_Staged():
return staged(_that.preview);case ImportPhaseView_Saving():
return saving();}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  idle,TResult? Function()?  choosing,TResult? Function()?  reading,TResult? Function( ImportPreviewView preview)?  staged,TResult? Function()?  saving,}) {final _that = this;
switch (_that) {
case ImportPhaseView_Idle() when idle != null:
return idle();case ImportPhaseView_Choosing() when choosing != null:
return choosing();case ImportPhaseView_Reading() when reading != null:
return reading();case ImportPhaseView_Staged() when staged != null:
return staged(_that.preview);case ImportPhaseView_Saving() when saving != null:
return saving();case _:
  return null;

}
}

}

/// @nodoc


class ImportPhaseView_Idle extends ImportPhaseView {
  const ImportPhaseView_Idle(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportPhaseView_Idle);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ImportPhaseView.idle()';
}


}




/// @nodoc


class ImportPhaseView_Choosing extends ImportPhaseView {
  const ImportPhaseView_Choosing(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportPhaseView_Choosing);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ImportPhaseView.choosing()';
}


}




/// @nodoc


class ImportPhaseView_Reading extends ImportPhaseView {
  const ImportPhaseView_Reading(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportPhaseView_Reading);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ImportPhaseView.reading()';
}


}




/// @nodoc


class ImportPhaseView_Staged extends ImportPhaseView {
  const ImportPhaseView_Staged({required this.preview}): super._();
  

 final  ImportPreviewView preview;

/// Create a copy of ImportPhaseView
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ImportPhaseView_StagedCopyWith<ImportPhaseView_Staged> get copyWith => _$ImportPhaseView_StagedCopyWithImpl<ImportPhaseView_Staged>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportPhaseView_Staged&&(identical(other.preview, preview) || other.preview == preview));
}


@override
int get hashCode => Object.hash(runtimeType,preview);

@override
String toString() {
  return 'ImportPhaseView.staged(preview: $preview)';
}


}

/// @nodoc
abstract mixin class $ImportPhaseView_StagedCopyWith<$Res> implements $ImportPhaseViewCopyWith<$Res> {
  factory $ImportPhaseView_StagedCopyWith(ImportPhaseView_Staged value, $Res Function(ImportPhaseView_Staged) _then) = _$ImportPhaseView_StagedCopyWithImpl;
@useResult
$Res call({
 ImportPreviewView preview
});




}
/// @nodoc
class _$ImportPhaseView_StagedCopyWithImpl<$Res>
    implements $ImportPhaseView_StagedCopyWith<$Res> {
  _$ImportPhaseView_StagedCopyWithImpl(this._self, this._then);

  final ImportPhaseView_Staged _self;
  final $Res Function(ImportPhaseView_Staged) _then;

/// Create a copy of ImportPhaseView
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? preview = null,}) {
  return _then(ImportPhaseView_Staged(
preview: null == preview ? _self.preview : preview // ignore: cast_nullable_to_non_nullable
as ImportPreviewView,
  ));
}


}

/// @nodoc


class ImportPhaseView_Saving extends ImportPhaseView {
  const ImportPhaseView_Saving(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportPhaseView_Saving);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ImportPhaseView.saving()';
}


}




/// @nodoc
mixin _$ImportPickOutcomeView {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportPickOutcomeView);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ImportPickOutcomeView()';
}


}

/// @nodoc
class $ImportPickOutcomeViewCopyWith<$Res>  {
$ImportPickOutcomeViewCopyWith(ImportPickOutcomeView _, $Res Function(ImportPickOutcomeView) __);
}


/// Adds pattern-matching-related methods to [ImportPickOutcomeView].
extension ImportPickOutcomeViewPatterns on ImportPickOutcomeView {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ImportPickOutcomeView_Staged value)?  staged,TResult Function( ImportPickOutcomeView_Cancelled value)?  cancelled,TResult Function( ImportPickOutcomeView_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ImportPickOutcomeView_Staged() when staged != null:
return staged(_that);case ImportPickOutcomeView_Cancelled() when cancelled != null:
return cancelled(_that);case ImportPickOutcomeView_Failed() when failed != null:
return failed(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ImportPickOutcomeView_Staged value)  staged,required TResult Function( ImportPickOutcomeView_Cancelled value)  cancelled,required TResult Function( ImportPickOutcomeView_Failed value)  failed,}){
final _that = this;
switch (_that) {
case ImportPickOutcomeView_Staged():
return staged(_that);case ImportPickOutcomeView_Cancelled():
return cancelled(_that);case ImportPickOutcomeView_Failed():
return failed(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ImportPickOutcomeView_Staged value)?  staged,TResult? Function( ImportPickOutcomeView_Cancelled value)?  cancelled,TResult? Function( ImportPickOutcomeView_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case ImportPickOutcomeView_Staged() when staged != null:
return staged(_that);case ImportPickOutcomeView_Cancelled() when cancelled != null:
return cancelled(_that);case ImportPickOutcomeView_Failed() when failed != null:
return failed(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( ImportPreviewView preview)?  staged,TResult Function()?  cancelled,TResult Function( TransferFailureView error)?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ImportPickOutcomeView_Staged() when staged != null:
return staged(_that.preview);case ImportPickOutcomeView_Cancelled() when cancelled != null:
return cancelled();case ImportPickOutcomeView_Failed() when failed != null:
return failed(_that.error);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( ImportPreviewView preview)  staged,required TResult Function()  cancelled,required TResult Function( TransferFailureView error)  failed,}) {final _that = this;
switch (_that) {
case ImportPickOutcomeView_Staged():
return staged(_that.preview);case ImportPickOutcomeView_Cancelled():
return cancelled();case ImportPickOutcomeView_Failed():
return failed(_that.error);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( ImportPreviewView preview)?  staged,TResult? Function()?  cancelled,TResult? Function( TransferFailureView error)?  failed,}) {final _that = this;
switch (_that) {
case ImportPickOutcomeView_Staged() when staged != null:
return staged(_that.preview);case ImportPickOutcomeView_Cancelled() when cancelled != null:
return cancelled();case ImportPickOutcomeView_Failed() when failed != null:
return failed(_that.error);case _:
  return null;

}
}

}

/// @nodoc


class ImportPickOutcomeView_Staged extends ImportPickOutcomeView {
  const ImportPickOutcomeView_Staged({required this.preview}): super._();
  

 final  ImportPreviewView preview;

/// Create a copy of ImportPickOutcomeView
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ImportPickOutcomeView_StagedCopyWith<ImportPickOutcomeView_Staged> get copyWith => _$ImportPickOutcomeView_StagedCopyWithImpl<ImportPickOutcomeView_Staged>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportPickOutcomeView_Staged&&(identical(other.preview, preview) || other.preview == preview));
}


@override
int get hashCode => Object.hash(runtimeType,preview);

@override
String toString() {
  return 'ImportPickOutcomeView.staged(preview: $preview)';
}


}

/// @nodoc
abstract mixin class $ImportPickOutcomeView_StagedCopyWith<$Res> implements $ImportPickOutcomeViewCopyWith<$Res> {
  factory $ImportPickOutcomeView_StagedCopyWith(ImportPickOutcomeView_Staged value, $Res Function(ImportPickOutcomeView_Staged) _then) = _$ImportPickOutcomeView_StagedCopyWithImpl;
@useResult
$Res call({
 ImportPreviewView preview
});




}
/// @nodoc
class _$ImportPickOutcomeView_StagedCopyWithImpl<$Res>
    implements $ImportPickOutcomeView_StagedCopyWith<$Res> {
  _$ImportPickOutcomeView_StagedCopyWithImpl(this._self, this._then);

  final ImportPickOutcomeView_Staged _self;
  final $Res Function(ImportPickOutcomeView_Staged) _then;

/// Create a copy of ImportPickOutcomeView
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? preview = null,}) {
  return _then(ImportPickOutcomeView_Staged(
preview: null == preview ? _self.preview : preview // ignore: cast_nullable_to_non_nullable
as ImportPreviewView,
  ));
}


}

/// @nodoc


class ImportPickOutcomeView_Cancelled extends ImportPickOutcomeView {
  const ImportPickOutcomeView_Cancelled(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportPickOutcomeView_Cancelled);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ImportPickOutcomeView.cancelled()';
}


}




/// @nodoc


class ImportPickOutcomeView_Failed extends ImportPickOutcomeView {
  const ImportPickOutcomeView_Failed({required this.error}): super._();
  

 final  TransferFailureView error;

/// Create a copy of ImportPickOutcomeView
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ImportPickOutcomeView_FailedCopyWith<ImportPickOutcomeView_Failed> get copyWith => _$ImportPickOutcomeView_FailedCopyWithImpl<ImportPickOutcomeView_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ImportPickOutcomeView_Failed&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode => Object.hash(runtimeType,error);

@override
String toString() {
  return 'ImportPickOutcomeView.failed(error: $error)';
}


}

/// @nodoc
abstract mixin class $ImportPickOutcomeView_FailedCopyWith<$Res> implements $ImportPickOutcomeViewCopyWith<$Res> {
  factory $ImportPickOutcomeView_FailedCopyWith(ImportPickOutcomeView_Failed value, $Res Function(ImportPickOutcomeView_Failed) _then) = _$ImportPickOutcomeView_FailedCopyWithImpl;
@useResult
$Res call({
 TransferFailureView error
});


$TransferFailureViewCopyWith<$Res> get error;

}
/// @nodoc
class _$ImportPickOutcomeView_FailedCopyWithImpl<$Res>
    implements $ImportPickOutcomeView_FailedCopyWith<$Res> {
  _$ImportPickOutcomeView_FailedCopyWithImpl(this._self, this._then);

  final ImportPickOutcomeView_Failed _self;
  final $Res Function(ImportPickOutcomeView_Failed) _then;

/// Create a copy of ImportPickOutcomeView
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? error = null,}) {
  return _then(ImportPickOutcomeView_Failed(
error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as TransferFailureView,
  ));
}

/// Create a copy of ImportPickOutcomeView
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$TransferFailureViewCopyWith<$Res> get error {
  
  return $TransferFailureViewCopyWith<$Res>(_self.error, (value) {
    return _then(_self.copyWith(error: value));
  });
}
}

/// @nodoc
mixin _$TransferFailureView {

 Enum get field0;



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TransferFailureView&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'TransferFailureView(field0: $field0)';
}


}

/// @nodoc
class $TransferFailureViewCopyWith<$Res>  {
$TransferFailureViewCopyWith(TransferFailureView _, $Res Function(TransferFailureView) __);
}


/// Adds pattern-matching-related methods to [TransferFailureView].
extension TransferFailureViewPatterns on TransferFailureView {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( TransferFailureView_Transfer value)?  transfer,TResult Function( TransferFailureView_File value)?  file,required TResult orElse(),}){
final _that = this;
switch (_that) {
case TransferFailureView_Transfer() when transfer != null:
return transfer(_that);case TransferFailureView_File() when file != null:
return file(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( TransferFailureView_Transfer value)  transfer,required TResult Function( TransferFailureView_File value)  file,}){
final _that = this;
switch (_that) {
case TransferFailureView_Transfer():
return transfer(_that);case TransferFailureView_File():
return file(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( TransferFailureView_Transfer value)?  transfer,TResult? Function( TransferFailureView_File value)?  file,}){
final _that = this;
switch (_that) {
case TransferFailureView_Transfer() when transfer != null:
return transfer(_that);case TransferFailureView_File() when file != null:
return file(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( TransferErrorView field0)?  transfer,TResult Function( FileErrorView field0)?  file,required TResult orElse(),}) {final _that = this;
switch (_that) {
case TransferFailureView_Transfer() when transfer != null:
return transfer(_that.field0);case TransferFailureView_File() when file != null:
return file(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( TransferErrorView field0)  transfer,required TResult Function( FileErrorView field0)  file,}) {final _that = this;
switch (_that) {
case TransferFailureView_Transfer():
return transfer(_that.field0);case TransferFailureView_File():
return file(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( TransferErrorView field0)?  transfer,TResult? Function( FileErrorView field0)?  file,}) {final _that = this;
switch (_that) {
case TransferFailureView_Transfer() when transfer != null:
return transfer(_that.field0);case TransferFailureView_File() when file != null:
return file(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class TransferFailureView_Transfer extends TransferFailureView {
  const TransferFailureView_Transfer(this.field0): super._();
  

@override final  TransferErrorView field0;

/// Create a copy of TransferFailureView
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TransferFailureView_TransferCopyWith<TransferFailureView_Transfer> get copyWith => _$TransferFailureView_TransferCopyWithImpl<TransferFailureView_Transfer>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TransferFailureView_Transfer&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'TransferFailureView.transfer(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $TransferFailureView_TransferCopyWith<$Res> implements $TransferFailureViewCopyWith<$Res> {
  factory $TransferFailureView_TransferCopyWith(TransferFailureView_Transfer value, $Res Function(TransferFailureView_Transfer) _then) = _$TransferFailureView_TransferCopyWithImpl;
@useResult
$Res call({
 TransferErrorView field0
});




}
/// @nodoc
class _$TransferFailureView_TransferCopyWithImpl<$Res>
    implements $TransferFailureView_TransferCopyWith<$Res> {
  _$TransferFailureView_TransferCopyWithImpl(this._self, this._then);

  final TransferFailureView_Transfer _self;
  final $Res Function(TransferFailureView_Transfer) _then;

/// Create a copy of TransferFailureView
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(TransferFailureView_Transfer(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as TransferErrorView,
  ));
}


}

/// @nodoc


class TransferFailureView_File extends TransferFailureView {
  const TransferFailureView_File(this.field0): super._();
  

@override final  FileErrorView field0;

/// Create a copy of TransferFailureView
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TransferFailureView_FileCopyWith<TransferFailureView_File> get copyWith => _$TransferFailureView_FileCopyWithImpl<TransferFailureView_File>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TransferFailureView_File&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'TransferFailureView.file(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $TransferFailureView_FileCopyWith<$Res> implements $TransferFailureViewCopyWith<$Res> {
  factory $TransferFailureView_FileCopyWith(TransferFailureView_File value, $Res Function(TransferFailureView_File) _then) = _$TransferFailureView_FileCopyWithImpl;
@useResult
$Res call({
 FileErrorView field0
});




}
/// @nodoc
class _$TransferFailureView_FileCopyWithImpl<$Res>
    implements $TransferFailureView_FileCopyWith<$Res> {
  _$TransferFailureView_FileCopyWithImpl(this._self, this._then);

  final TransferFailureView_File _self;
  final $Res Function(TransferFailureView_File) _then;

/// Create a copy of TransferFailureView
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(TransferFailureView_File(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as FileErrorView,
  ));
}


}

/// @nodoc
mixin _$UnimportableReasonView {

 BigInt get count;
/// Create a copy of UnimportableReasonView
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$UnimportableReasonViewCopyWith<UnimportableReasonView> get copyWith => _$UnimportableReasonViewCopyWithImpl<UnimportableReasonView>(this as UnimportableReasonView, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is UnimportableReasonView&&(identical(other.count, count) || other.count == count));
}


@override
int get hashCode => Object.hash(runtimeType,count);

@override
String toString() {
  return 'UnimportableReasonView(count: $count)';
}


}

/// @nodoc
abstract mixin class $UnimportableReasonViewCopyWith<$Res>  {
  factory $UnimportableReasonViewCopyWith(UnimportableReasonView value, $Res Function(UnimportableReasonView) _then) = _$UnimportableReasonViewCopyWithImpl;
@useResult
$Res call({
 BigInt count
});




}
/// @nodoc
class _$UnimportableReasonViewCopyWithImpl<$Res>
    implements $UnimportableReasonViewCopyWith<$Res> {
  _$UnimportableReasonViewCopyWithImpl(this._self, this._then);

  final UnimportableReasonView _self;
  final $Res Function(UnimportableReasonView) _then;

/// Create a copy of UnimportableReasonView
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') @override $Res call({Object? count = null,}) {
  return _then(_self.copyWith(
count: null == count ? _self.count : count // ignore: cast_nullable_to_non_nullable
as BigInt,
  ));
}

}


/// Adds pattern-matching-related methods to [UnimportableReasonView].
extension UnimportableReasonViewPatterns on UnimportableReasonView {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( UnimportableReasonView_PasskeyMissingPrivateKey value)?  passkeyMissingPrivateKey,TResult Function( UnimportableReasonView_AttachmentNotBundled value)?  attachmentNotBundled,required TResult orElse(),}){
final _that = this;
switch (_that) {
case UnimportableReasonView_PasskeyMissingPrivateKey() when passkeyMissingPrivateKey != null:
return passkeyMissingPrivateKey(_that);case UnimportableReasonView_AttachmentNotBundled() when attachmentNotBundled != null:
return attachmentNotBundled(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( UnimportableReasonView_PasskeyMissingPrivateKey value)  passkeyMissingPrivateKey,required TResult Function( UnimportableReasonView_AttachmentNotBundled value)  attachmentNotBundled,}){
final _that = this;
switch (_that) {
case UnimportableReasonView_PasskeyMissingPrivateKey():
return passkeyMissingPrivateKey(_that);case UnimportableReasonView_AttachmentNotBundled():
return attachmentNotBundled(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( UnimportableReasonView_PasskeyMissingPrivateKey value)?  passkeyMissingPrivateKey,TResult? Function( UnimportableReasonView_AttachmentNotBundled value)?  attachmentNotBundled,}){
final _that = this;
switch (_that) {
case UnimportableReasonView_PasskeyMissingPrivateKey() when passkeyMissingPrivateKey != null:
return passkeyMissingPrivateKey(_that);case UnimportableReasonView_AttachmentNotBundled() when attachmentNotBundled != null:
return attachmentNotBundled(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( BigInt count)?  passkeyMissingPrivateKey,TResult Function( BigInt count)?  attachmentNotBundled,required TResult orElse(),}) {final _that = this;
switch (_that) {
case UnimportableReasonView_PasskeyMissingPrivateKey() when passkeyMissingPrivateKey != null:
return passkeyMissingPrivateKey(_that.count);case UnimportableReasonView_AttachmentNotBundled() when attachmentNotBundled != null:
return attachmentNotBundled(_that.count);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( BigInt count)  passkeyMissingPrivateKey,required TResult Function( BigInt count)  attachmentNotBundled,}) {final _that = this;
switch (_that) {
case UnimportableReasonView_PasskeyMissingPrivateKey():
return passkeyMissingPrivateKey(_that.count);case UnimportableReasonView_AttachmentNotBundled():
return attachmentNotBundled(_that.count);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( BigInt count)?  passkeyMissingPrivateKey,TResult? Function( BigInt count)?  attachmentNotBundled,}) {final _that = this;
switch (_that) {
case UnimportableReasonView_PasskeyMissingPrivateKey() when passkeyMissingPrivateKey != null:
return passkeyMissingPrivateKey(_that.count);case UnimportableReasonView_AttachmentNotBundled() when attachmentNotBundled != null:
return attachmentNotBundled(_that.count);case _:
  return null;

}
}

}

/// @nodoc


class UnimportableReasonView_PasskeyMissingPrivateKey extends UnimportableReasonView {
  const UnimportableReasonView_PasskeyMissingPrivateKey({required this.count}): super._();
  

@override final  BigInt count;

/// Create a copy of UnimportableReasonView
/// with the given fields replaced by the non-null parameter values.
@override @JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$UnimportableReasonView_PasskeyMissingPrivateKeyCopyWith<UnimportableReasonView_PasskeyMissingPrivateKey> get copyWith => _$UnimportableReasonView_PasskeyMissingPrivateKeyCopyWithImpl<UnimportableReasonView_PasskeyMissingPrivateKey>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is UnimportableReasonView_PasskeyMissingPrivateKey&&(identical(other.count, count) || other.count == count));
}


@override
int get hashCode => Object.hash(runtimeType,count);

@override
String toString() {
  return 'UnimportableReasonView.passkeyMissingPrivateKey(count: $count)';
}


}

/// @nodoc
abstract mixin class $UnimportableReasonView_PasskeyMissingPrivateKeyCopyWith<$Res> implements $UnimportableReasonViewCopyWith<$Res> {
  factory $UnimportableReasonView_PasskeyMissingPrivateKeyCopyWith(UnimportableReasonView_PasskeyMissingPrivateKey value, $Res Function(UnimportableReasonView_PasskeyMissingPrivateKey) _then) = _$UnimportableReasonView_PasskeyMissingPrivateKeyCopyWithImpl;
@override @useResult
$Res call({
 BigInt count
});




}
/// @nodoc
class _$UnimportableReasonView_PasskeyMissingPrivateKeyCopyWithImpl<$Res>
    implements $UnimportableReasonView_PasskeyMissingPrivateKeyCopyWith<$Res> {
  _$UnimportableReasonView_PasskeyMissingPrivateKeyCopyWithImpl(this._self, this._then);

  final UnimportableReasonView_PasskeyMissingPrivateKey _self;
  final $Res Function(UnimportableReasonView_PasskeyMissingPrivateKey) _then;

/// Create a copy of UnimportableReasonView
/// with the given fields replaced by the non-null parameter values.
@override @pragma('vm:prefer-inline') $Res call({Object? count = null,}) {
  return _then(UnimportableReasonView_PasskeyMissingPrivateKey(
count: null == count ? _self.count : count // ignore: cast_nullable_to_non_nullable
as BigInt,
  ));
}


}

/// @nodoc


class UnimportableReasonView_AttachmentNotBundled extends UnimportableReasonView {
  const UnimportableReasonView_AttachmentNotBundled({required this.count}): super._();
  

@override final  BigInt count;

/// Create a copy of UnimportableReasonView
/// with the given fields replaced by the non-null parameter values.
@override @JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$UnimportableReasonView_AttachmentNotBundledCopyWith<UnimportableReasonView_AttachmentNotBundled> get copyWith => _$UnimportableReasonView_AttachmentNotBundledCopyWithImpl<UnimportableReasonView_AttachmentNotBundled>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is UnimportableReasonView_AttachmentNotBundled&&(identical(other.count, count) || other.count == count));
}


@override
int get hashCode => Object.hash(runtimeType,count);

@override
String toString() {
  return 'UnimportableReasonView.attachmentNotBundled(count: $count)';
}


}

/// @nodoc
abstract mixin class $UnimportableReasonView_AttachmentNotBundledCopyWith<$Res> implements $UnimportableReasonViewCopyWith<$Res> {
  factory $UnimportableReasonView_AttachmentNotBundledCopyWith(UnimportableReasonView_AttachmentNotBundled value, $Res Function(UnimportableReasonView_AttachmentNotBundled) _then) = _$UnimportableReasonView_AttachmentNotBundledCopyWithImpl;
@override @useResult
$Res call({
 BigInt count
});




}
/// @nodoc
class _$UnimportableReasonView_AttachmentNotBundledCopyWithImpl<$Res>
    implements $UnimportableReasonView_AttachmentNotBundledCopyWith<$Res> {
  _$UnimportableReasonView_AttachmentNotBundledCopyWithImpl(this._self, this._then);

  final UnimportableReasonView_AttachmentNotBundled _self;
  final $Res Function(UnimportableReasonView_AttachmentNotBundled) _then;

/// Create a copy of UnimportableReasonView
/// with the given fields replaced by the non-null parameter values.
@override @pragma('vm:prefer-inline') $Res call({Object? count = null,}) {
  return _then(UnimportableReasonView_AttachmentNotBundled(
count: null == count ? _self.count : count // ignore: cast_nullable_to_non_nullable
as BigInt,
  ));
}


}

/// @nodoc
mixin _$VaultExportOutcomeView {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is VaultExportOutcomeView);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'VaultExportOutcomeView()';
}


}

/// @nodoc
class $VaultExportOutcomeViewCopyWith<$Res>  {
$VaultExportOutcomeViewCopyWith(VaultExportOutcomeView _, $Res Function(VaultExportOutcomeView) __);
}


/// Adds pattern-matching-related methods to [VaultExportOutcomeView].
extension VaultExportOutcomeViewPatterns on VaultExportOutcomeView {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( VaultExportOutcomeView_Exported value)?  exported,TResult Function( VaultExportOutcomeView_Cancelled value)?  cancelled,TResult Function( VaultExportOutcomeView_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case VaultExportOutcomeView_Exported() when exported != null:
return exported(_that);case VaultExportOutcomeView_Cancelled() when cancelled != null:
return cancelled(_that);case VaultExportOutcomeView_Failed() when failed != null:
return failed(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( VaultExportOutcomeView_Exported value)  exported,required TResult Function( VaultExportOutcomeView_Cancelled value)  cancelled,required TResult Function( VaultExportOutcomeView_Failed value)  failed,}){
final _that = this;
switch (_that) {
case VaultExportOutcomeView_Exported():
return exported(_that);case VaultExportOutcomeView_Cancelled():
return cancelled(_that);case VaultExportOutcomeView_Failed():
return failed(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( VaultExportOutcomeView_Exported value)?  exported,TResult? Function( VaultExportOutcomeView_Cancelled value)?  cancelled,TResult? Function( VaultExportOutcomeView_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case VaultExportOutcomeView_Exported() when exported != null:
return exported(_that);case VaultExportOutcomeView_Cancelled() when cancelled != null:
return cancelled(_that);case VaultExportOutcomeView_Failed() when failed != null:
return failed(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( ExportFormatView format)?  exported,TResult Function()?  cancelled,TResult Function( TransferFailureView error)?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case VaultExportOutcomeView_Exported() when exported != null:
return exported(_that.format);case VaultExportOutcomeView_Cancelled() when cancelled != null:
return cancelled();case VaultExportOutcomeView_Failed() when failed != null:
return failed(_that.error);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( ExportFormatView format)  exported,required TResult Function()  cancelled,required TResult Function( TransferFailureView error)  failed,}) {final _that = this;
switch (_that) {
case VaultExportOutcomeView_Exported():
return exported(_that.format);case VaultExportOutcomeView_Cancelled():
return cancelled();case VaultExportOutcomeView_Failed():
return failed(_that.error);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( ExportFormatView format)?  exported,TResult? Function()?  cancelled,TResult? Function( TransferFailureView error)?  failed,}) {final _that = this;
switch (_that) {
case VaultExportOutcomeView_Exported() when exported != null:
return exported(_that.format);case VaultExportOutcomeView_Cancelled() when cancelled != null:
return cancelled();case VaultExportOutcomeView_Failed() when failed != null:
return failed(_that.error);case _:
  return null;

}
}

}

/// @nodoc


class VaultExportOutcomeView_Exported extends VaultExportOutcomeView {
  const VaultExportOutcomeView_Exported({required this.format}): super._();
  

 final  ExportFormatView format;

/// Create a copy of VaultExportOutcomeView
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$VaultExportOutcomeView_ExportedCopyWith<VaultExportOutcomeView_Exported> get copyWith => _$VaultExportOutcomeView_ExportedCopyWithImpl<VaultExportOutcomeView_Exported>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is VaultExportOutcomeView_Exported&&(identical(other.format, format) || other.format == format));
}


@override
int get hashCode => Object.hash(runtimeType,format);

@override
String toString() {
  return 'VaultExportOutcomeView.exported(format: $format)';
}


}

/// @nodoc
abstract mixin class $VaultExportOutcomeView_ExportedCopyWith<$Res> implements $VaultExportOutcomeViewCopyWith<$Res> {
  factory $VaultExportOutcomeView_ExportedCopyWith(VaultExportOutcomeView_Exported value, $Res Function(VaultExportOutcomeView_Exported) _then) = _$VaultExportOutcomeView_ExportedCopyWithImpl;
@useResult
$Res call({
 ExportFormatView format
});




}
/// @nodoc
class _$VaultExportOutcomeView_ExportedCopyWithImpl<$Res>
    implements $VaultExportOutcomeView_ExportedCopyWith<$Res> {
  _$VaultExportOutcomeView_ExportedCopyWithImpl(this._self, this._then);

  final VaultExportOutcomeView_Exported _self;
  final $Res Function(VaultExportOutcomeView_Exported) _then;

/// Create a copy of VaultExportOutcomeView
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? format = null,}) {
  return _then(VaultExportOutcomeView_Exported(
format: null == format ? _self.format : format // ignore: cast_nullable_to_non_nullable
as ExportFormatView,
  ));
}


}

/// @nodoc


class VaultExportOutcomeView_Cancelled extends VaultExportOutcomeView {
  const VaultExportOutcomeView_Cancelled(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is VaultExportOutcomeView_Cancelled);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'VaultExportOutcomeView.cancelled()';
}


}




/// @nodoc


class VaultExportOutcomeView_Failed extends VaultExportOutcomeView {
  const VaultExportOutcomeView_Failed({required this.error}): super._();
  

 final  TransferFailureView error;

/// Create a copy of VaultExportOutcomeView
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$VaultExportOutcomeView_FailedCopyWith<VaultExportOutcomeView_Failed> get copyWith => _$VaultExportOutcomeView_FailedCopyWithImpl<VaultExportOutcomeView_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is VaultExportOutcomeView_Failed&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode => Object.hash(runtimeType,error);

@override
String toString() {
  return 'VaultExportOutcomeView.failed(error: $error)';
}


}

/// @nodoc
abstract mixin class $VaultExportOutcomeView_FailedCopyWith<$Res> implements $VaultExportOutcomeViewCopyWith<$Res> {
  factory $VaultExportOutcomeView_FailedCopyWith(VaultExportOutcomeView_Failed value, $Res Function(VaultExportOutcomeView_Failed) _then) = _$VaultExportOutcomeView_FailedCopyWithImpl;
@useResult
$Res call({
 TransferFailureView error
});


$TransferFailureViewCopyWith<$Res> get error;

}
/// @nodoc
class _$VaultExportOutcomeView_FailedCopyWithImpl<$Res>
    implements $VaultExportOutcomeView_FailedCopyWith<$Res> {
  _$VaultExportOutcomeView_FailedCopyWithImpl(this._self, this._then);

  final VaultExportOutcomeView_Failed _self;
  final $Res Function(VaultExportOutcomeView_Failed) _then;

/// Create a copy of VaultExportOutcomeView
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? error = null,}) {
  return _then(VaultExportOutcomeView_Failed(
error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as TransferFailureView,
  ));
}

/// Create a copy of VaultExportOutcomeView
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$TransferFailureViewCopyWith<$Res> get error {
  
  return $TransferFailureViewCopyWith<$Res>(_self.error, (value) {
    return _then(_self.copyWith(error: value));
  });
}
}

// dart format on
