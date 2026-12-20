@gui @workspace
Feature: Desktop 3D Camera Navigation, Interactive Placement, Sketch Drawing, Preferences, and Workspace Panels
  As a CNC Machinist
  I want standard camera views, mouse navigation presets, keyboard browser navigation, interactive face and edge alignment, click-to-place workholding, interactive 2D sketch drawing, saved preferences, Command Palette actions, Post-Processor tabs, About details, simulation metrology cards, and backplot diagnostic jumps to behave predictably
  So that every everyday desktop interaction feels direct, reversible, and visually stable

  Scenario: Switching standard camera views aligns the 3D viewport eye and up vectors to expected axis normals
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I cycle through standard camera views in the 3D viewport
    Then each standard camera view aligns forward, right, and up vectors within tolerance

  Scenario: Toggling 3D viewport projection switches between perspective and orthographic modes
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I toggle perspective and orthographic projection mode in the 3D viewport
    Then toggling projection switches modes and restores finite projection parameters

  Scenario Outline: Orbiting, panning, and zooming the 3D viewport honors the <preset> mouse navigation preset
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I orbit, pan, and zoom the 3D viewport using the <preset> mouse navigation preset
    Then the <preset> mouse navigation preset produces non-zero orbit, pan, and zoom camera deltas

    Examples:
      | preset          |
      | fusion-360      |
      | solidworks      |
      | freecad-blender |

  Scenario: Navigating the Project Browser tree with arrow keys moves selection focus and toggles row expansion
    Given an open desktop workspace
    And an open project with inspector-selection-hierarchy in the Project Browser
    When I navigate, expand, and collapse rows in the Project Browser using arrow keys
    Then arrow key navigation moves focus and toggles row expansion across 10 audited frames

  Scenario: Triggering the Project Browser rename shortcut commits a new row name
    Given an open desktop workspace
    And an open project with inspector-selection-hierarchy in the Project Browser
    When I rename the focused row in the Project Browser using the keyboard shortcut
    Then the Project Browser keyboard rename shortcut updates the selected item name

  Scenario: Triggering the Project Browser delete shortcut removes the selected row
    Given an open desktop workspace
    And an open project with inspector-selection-hierarchy in the Project Browser
    When I delete the focused row in the Project Browser using the keyboard shortcut
    Then the Project Browser keyboard delete shortcut decrements the item count by 1

  Scenario: Picking a planar face to lay flat aligns the picked face normal with positive Z
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model with planar faces and straight edges
    When I pick a part face to lay flat in the 3D viewport
    Then the setup orientation aligns the picked face normal with positive Z

  Scenario: Picking a straight edge to align rotates setup orientation along the target axis
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model with planar faces and straight edges
    When I pick a part edge to align in the 3D viewport
    Then the setup orientation aligns the picked edge along the target axis while preserving Z

  Scenario: Placing a toe clamp interactively in the 3D viewport attaches it at the clicked coordinates
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I place a toe clamp interactively in the 3D viewport
    Then the active setup contains the placed toe clamp at the clicked XY coordinates

  Scenario: Placing a cylindrical keep-out region interactively in the 3D viewport attaches it at the clicked coordinates
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I place a cylindrical keep-out region interactively in the 3D viewport
    Then the active setup contains the placed cylindrical keep-out region at the clicked XY coordinates

  Scenario Outline: Drawing a <shape> interactively in the 2D sketch editor builds closed sketch geometry
    Given an open desktop workspace
    And an open project with sketch in the Project Browser
    When I draw a <shape> interactively in the 2D sketch editor
    Then the active 2D sketch stores the drawn <shape> entity with closed geometry and zero exotic glyphs

    Examples:
      | shape       |
      | rectangle   |
      | circle      |
      | slot        |
      | polygon     |
      | bolt-circle |

  Scenario: Saving desktop preferences persists theme and display unit choices across reload
    Given an open desktop workspace
    When I change theme and display unit preferences and save preferences
    Then reloading saved desktop preferences preserves the theme and display unit with layout drift within 1 px

  Scenario: Resetting workspace layout restores default dock split proportions
    Given an open desktop workspace
    When I reset the workspace layout from perturbed panel proportions
    Then resetting the workspace layout restores default dock split proportions

  Scenario: Searching and executing a workspace action from the Command Palette creates the target operation
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I search and execute a workspace action from the Command Palette
    Then the Command Palette action increments operation count with modal layout drift within 1 px

  Scenario: Browsing every Post-Processor profile tab renders tab contents with stable layout
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I browse every Post-Processor profile tab
    Then every Post-Processor profile tab renders content with modal layout drift within 1 px and zero exotic glyphs

  Scenario: Opening the About dialog displays application version, build, and license details with stable layout
    Given an open desktop workspace
    When I open the About ChipCutter dialog
    Then the About dialog displays the application version, platform, and license details with stable layout

  Scenario: Reviewing a multi-setup stock simulation displays setup timeline entries and metrology summary cards consistently
    Given an open desktop workspace
    And the workspace contains multi-setup stock simulation and metrology results
    When I review the multi-setup simulation timeline and metrology summary cards
    Then the simulation panel displays per-setup progress cards and consistent metrology readouts with stable layout

  Scenario: Inspecting standalone backplot diagnostics highlights the offending line in the G-code preview
    Given an open desktop workspace
    And standalone backplot mode has loaded an external G-code file with verification diagnostics
    When I select a diagnostic entry in the standalone backplot diagnostics panel
    Then the G-code preview jumps to and highlights the offending line with layout drift within 1 px
