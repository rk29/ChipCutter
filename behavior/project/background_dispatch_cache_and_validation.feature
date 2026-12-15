@project
Feature: Background Toolpath Generation, Selective Regeneration, Validation Diagnostics, Backplot Bindings, and Pure-2D Ordering
  As a CNC Machinist
  I want background toolpath generation to report progress and cancel cleanly, unaffected operations to reuse prior toolpaths when unrelated edits occur, validation to catch each invalid project configuration explicitly, standalone backplot to bind explicit stock and tool libraries, and pure-2D projects to reorder sketches and operations reliably
  So that larger machining projects stay responsive, accurate, and safe to validate and manage

  @ignore
  Scenario: Running background multi-operation toolpath generation reports staged progress and completes all operations cleanly
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a flat-endmill cutter
    When I start background toolpath generation for the setup
    Then background toolpath generation reports staged progress and completes with valid toolpaths for every operation

  @ignore
  Scenario: Cancelling an in-flight background toolpath generation stops cleanly without corrupting setup state
    Given a circular-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-adaptive operation with a flat-endmill cutter
    And a 3d-parallel operation with a ball-nose cutter
    When I start and cancel background toolpath generation for the setup
    Then background toolpath generation stops cleanly without leaving partial or corrupt toolpath results

  @ignore
  Scenario: Editing one operation or keep-out regenerates only affected operations while reusing unchanged toolpaths
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a flat-endmill cutter
    When I generate toolpaths for the setup
    And I edit cutting parameters on the second operation only
    And I generate toolpaths for the setup
    And I add a keep-out region affecting the setup and regenerate toolpaths
    Then editing the second operation reuses the first operation's generated toolpath while regenerating only the second operation
    And adding a keep-out region regenerates the affected setup operations cleanly

  @ignore
  Scenario: Project validation catches missing tool references, zero spindle speed, excluded target bodies, and rotary operations on a 3-axis machine
    Given projects with invalid configurations covering missing-tool-reference, zero-spindle-speed, excluded-target-body, and rotary-op-on-3-axis-machine
    When I validate each invalid project configuration
    Then project validation reports a clear missing-tool-reference error
    And project validation reports a clear zero-spindle-speed error
    And project validation reports a clear excluded-target-body error
    And project validation reports a clear rotary-op-on-3-axis-machine error

  @ignore
  Scenario: Binding explicit box and cylindrical stock and a tool library to standalone backplot persists and resolves accurately
    Given an external G-code file containing a valid multi-pass cutting program
    When I open the external G-code file in standalone backplot mode
    And I bind explicit box stock, cylindrical stock, and a project tool library to the standalone backplot session
    Then standalone backplot resolves the bound stock dimensions and assigned cutting tools accurately

  @ignore
  Scenario: Creating a pure-2D sheet project and reordering sketches and operations preserves project integrity
    Given a new pure-2D sheet project with generated board dimensions
    When I add multiple sketches and operations and reorder them in the project
    And I validate the project
    Then the reordered sketches and operations appear in the updated sequence
    And project validation reports zero-errors
