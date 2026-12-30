//! Closed-set [`StepParam`] domain enums for GUI, Project Browser, Workspace, Undo/Redo, and MCP
//! automation BDD step templates.

use crate::registry::StepRegistry;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<ViewportPickRole>();
    reg.register_param::<BrowserDupTarget>();
    reg.register_param::<AutomationServerMode>();
    reg.register_param::<FormulaInputKind>();
    reg.register_param::<GalleryFilterAction>();
    reg.register_param::<BrowserProjectFixture>();
    reg.register_param::<BrowserHoverTarget>();
    reg.register_param::<BrowserRowKind>();
    reg.register_param::<BrowserRowToggleControl>();
    reg.register_param::<InlineRenameAction>();
    reg.register_param::<InlineRenameOutcome>();
    reg.register_param::<HistoryAction>();
    reg.register_param::<McpResourceKind>();
}

define_step_param! {
    /// Target role for 3D viewport CAD geometry picking (`cutting` vs `keep-out`).
    pub enum ViewportPickRole {
        Cutting => "cutting",
        KeepOut => "keep-out",
    }

    /// Project Browser tree item duplicated via its context menu (`fixture` vs `setup`).
    pub enum BrowserDupTarget {
        Fixture => "fixture",
        Setup => "setup",
    }

    /// Embedded desktop MCP automation server binding/auth configuration mode.
    pub enum AutomationServerMode {
        Local => "local",
        AuthenticatedNetwork => "authenticated-network",
        UnauthenticatedNetwork => "unauthenticated-network",
    }

    /// Formula expression input test case covering arithmetic, functions, imperial defaults, and errors.
    pub enum FormulaInputKind {
        ValidMixedUnitAndVariables => "valid-mixed-unit-and-variable-formulas",
        InvalidExpression => "invalid-formula-expression",
        TrigAndAngleFormulas => "trig-and-angle-formulas",
        MinMaxSqrtAbsFormulas => "min-max-sqrt-abs-formulas",
        ImperialDefaultUnitFormulas => "imperial-default-unit-formulas",
        InvalidMathDiagnosticFormulas => "invalid-math-diagnostic-formulas",
    }

    /// Sample Projects Gallery filter interaction step.
    pub enum GalleryFilterAction {
        SwitchCategories => "switching-category-filters",
        SearchQuery => "entering-search-query",
        ClearFilter => "clearing-filter",
    }

    /// Preconfigured Project Browser workspace fixture for GUI interaction scenarios.
    pub enum BrowserProjectFixture {
        HiddenOperation => "hidden-operation",
        NamedOperation => "named-operation",
        KeepOutAndSetups => "keep-out-region-and-setups",
        Sketch => "sketch",
        ContextMenuItems => "context-menu-items",
        InspectorSelectionHierarchy => "inspector-selection-hierarchy",
        MultipleReorderableSections => "multiple-reorderable-sections",
    }

    /// Target Project Browser row or control hovered during hover-stationarity tests.
    pub enum BrowserHoverTarget {
        HiddenOpVisibility => "hidden-operation-visibility-control",
        KeepOutSuppression => "keep-out-region-suppression-control",
        SingleSetupRow => "single-setup-row",
        FirstSetupRowAfterAddingSecond => "first-setup-row-after-adding-second",
        SketchVisibility => "sketch-visibility-control",
    }

    /// Project Browser tree row category verified for hover-control stationarity and leftmost Delete.
    pub enum BrowserRowKind {
        Operation => "operation",
        KeepOutRegion => "keep-out-region",
        Setup => "setup",
        Sketch => "sketch",
    }

    /// Project Browser row status toggle control clicked to verify safe non-destructive toggling.
    pub enum BrowserRowToggleControl {
        OperationVisibility => "operation-visibility-control",
        KeepOutSuppression => "keep-out-suppression-control",
        SketchVisibility => "sketch-visibility-control",
    }

    /// Inline rename completion gesture in the Project Browser.
    pub enum InlineRenameAction {
        CancelWithEscape => "canceling-with-escape",
        CommitWithEnter => "committing-with-enter",
    }

    /// Expected operation-name outcome after finishing inline rename.
    pub enum InlineRenameOutcome {
        CancelsAndPreservesOriginal => "cancels-and-preserves-original",
        CommitsAndAppliesNew => "commits-and-applies-new",
    }

    /// Document history traversal command (`Undo` vs `Redo`).
    pub enum HistoryAction {
        Undo => "undo",
        Redo => "redo",
    }

    /// MCP resource catalog groups (`project-and-catalog` static vs `setup-and-operation` templates).
    pub enum McpResourceKind {
        ProjectAndCatalog => "project-and-catalog",
        SetupAndOperation => "setup-and-operation",
    }
}
