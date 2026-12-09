@cam @3d
Feature: 3D Adaptive Roughing Step-Ups, Cavity Entry, Rest Machining, and Validation
  As a CNC Machinist
  I want 3D Adaptive roughing to peel sloped terraces with fine step-ups, land cleanly on horizontal flats, enter enclosed cavities via helical ramps with full-clearance retracts, support both preceding-operation and analytical previous-tool rest machining, and reject pure-2D setups clearly
  So that 3D roughing removes bulk stock safely and leaves uniform finishing allowance across slopes, flats, and tight internal corners

  @ignore
  Scenario: 3D Adaptive roughing with fine step-ups and flat-plateau detection removes slope terraces and lands cleanly on horizontal flats
    Given a stepped-sloped-dome 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-adaptive operation with a flat-endmill cutter
    And the operation uses coarse-only-no-flats-adaptive-3d
    And a 3d-adaptive operation with a flat-endmill cutter
    And the operation uses fine-stepup-and-detect-flats-adaptive-3d
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the fine step-up and flat-detecting 3D Adaptive operation inserts intermediate terrace passes and exact flat-plateau levels
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: 3D Adaptive roughing inside an enclosed 3D cavity enters via a helical ramp and honors full-clearance retracts
    Given a closed-cavity-mold 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-adaptive operation with a smaller-flat-endmill cutter
    And the operation uses enclosed-cavity-helical-full-clearance
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the enclosed 3D cavity rougher enters via a helical ramp inside the cavity and retracts to full clearance between regions
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: Same-setup 3D Adaptive rest roughing from preceding operations removes only remaining stock left by a larger rougher
    Given a stepped-sloped-dome 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-adaptive operation with a larger-flat-endmill cutter
    And the operation uses radial-stock-to-leave
    And a 3d-adaptive operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the preceding-operation 3D Adaptive rest rougher restricts passes to regions left uncut by the larger rougher
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: Analytical previous-tool 3D Adaptive rest roughing removes tight-corner material unreachable by a larger reference cutter without an upstream operation
    Given a closed-cavity-mold 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-adaptive operation with a smaller-flat-endmill cutter
    And the operation uses full-clearing-adaptive-3d
    And a 3d-adaptive operation with a smaller-flat-endmill cutter
    And the operation uses analytical-previous-tool-rest-adaptive-3d
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the analytical previous-tool 3D Adaptive rest rougher skips wide open stock and cuts only tight cavity corners unreachable by the larger reference cutter
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: Attempting 3D Adaptive roughing in a pure-2D setup without a 3D model fails with a clear error
    Given a pure-2d setup with rectangular-box stock
    And a 3d-adaptive operation with a flat-endmill cutter
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with an actionable error
