@inspector
Feature: Desktop Operation, Setup, and Sketch Inspectors and Configuration Dialogs
  As a CNC Machinist
  I want Operation, Setup, and Sketch Inspector tabs plus Tool Library, Machine Manager, Post-Processor, Settings, Project Properties, workholding wizard, and import dialogs to edit project state with falsifiable feedback and standalone Undo support
  So that every interactive CAM configuration workflow in the desktop interface is dependable and reversible

  @gui
  Scenario: Browsing all 2.5D and specialty Operation Inspector Passes tabs renders every strategy with 0 exotic glyphs
    Given an open desktop workspace
    And a workspace project containing 2.5D and specialty machining operations
    When I browse every 2.5D and specialty Operation Inspector Passes tab
    Then all 9 2.5D and specialty Operation Inspector Passes tabs render non-empty text with 0 exotic glyphs

  @gui
  Scenario: Editing the active 2.5D operation stepdown marks the operation Dirty
    Given an open desktop workspace
    And a workspace project containing 2.5D and specialty machining operations
    When I edit the active 2.5D operation stepdown in the Operation Inspector
    Then the active 2.5D operation stepdown changes and its status becomes Dirty

  @gui
  Scenario: Undoing a 2.5D operation stepdown edit restores the prior stepdown and Clean status
    Given an open desktop workspace
    And a workspace project containing 2.5D and specialty machining operations
    And the active 2.5D operation stepdown has been edited in the Operation Inspector
    When I invoke undo
    Then the active 2.5D operation restores its original stepdown and Clean status

  @gui
  Scenario: Browsing all 3D surface and 4-axis rotary Operation Inspector Passes tabs renders every strategy
    Given an open desktop workspace
    And a workspace project containing 3D surfacing and 4-axis rotary operations
    When I browse every 3D surface and 4-axis rotary Operation Inspector Passes tab
    Then all 8 3D surface and 4-axis rotary Operation Inspector Passes tabs render non-empty text with 0 exotic glyphs

  @gui
  Scenario: Editing the active 3D Parallel operation stepover updates the strategy parameter
    Given an open desktop workspace
    And a workspace project containing 3D surfacing and 4-axis rotary operations
    When I edit the active 3D Parallel operation stepover in the Operation Inspector
    Then the active 3D Parallel operation stepover changes to the new value

  @gui
  Scenario: Undoing a 3D Parallel operation stepover edit restores the prior stepover
    Given an open desktop workspace
    And a workspace project containing 3D surfacing and 4-axis rotary operations
    And the active 3D Parallel operation stepover has been edited in the Operation Inspector
    When I invoke undo
    Then the active 3D Parallel operation restores its original stepover

  @gui
  Scenario: Browsing all 5 shared Operation Inspector tabs renders non-empty text with 0 exotic glyphs
    Given an open desktop workspace
    And a workspace project containing an operation with a machinability hazard
    When I browse all 5 shared Operation Inspector tabs
    Then all 5 shared Operation Inspector tabs render non-empty text with 0 exotic glyphs

  @gui
  Scenario: Applying the Machinability Advisor one-click fix reduces the cutting hazard
    Given an open desktop workspace
    And a workspace project containing an operation with a machinability hazard
    When I run the Machinability Advisor on the setup
    And I apply the one-click Machinability Advisor fix in the Operation Inspector
    Then the Machinability Advisor fix reduces the hazard severity or finding count and updates operation parameters

  @gui
  Scenario Outline: Configuring the <tab> section in the Setup Inspector applies the edited setup parameter
    Given an open desktop workspace
    And a workspace project configured for multi-part, fixture-plate, and rotary setup inspection
    When I open the Setup Inspector and apply the <tab> configuration edit
    Then the Setup Inspector renders <tab> controls with 0 exotic glyphs and persists the <tab> edit

    Examples:
      | tab            |
      | stock          |
      | heights        |
      | fixture-plate  |
      | rotary         |
      | part-placement |

  @gui
  Scenario: Creating a cutter, editing geometry, and adding a cutting preset in the Tool Library dialog persists changes
    Given an open desktop workspace
    When I open the Tool Library dialog
    And I create a cutter, edit its geometry, and add a material cutting preset
    Then the Tool Library dialog stays within 1 px drift across 10 frames and persists the created cutter, ball geometry, and new preset

  @gui
  Scenario: Cloning and deleting a custom cutter in the Tool Library dialog returns the global tool count to baseline
    Given an open desktop workspace
    When I open the Tool Library dialog
    And I clone and delete a custom cutter in the Tool Library dialog
    Then cloning increases the global tool count and deleting returns it to the prior count

  @gui
  Scenario: Importing a Fusion 360 tool library and embedding a cutter populates the Project Tool Inspector
    Given an open desktop workspace
    When I open the Tool Library dialog
    And I import a Fusion 360 tool library and embed a cutter into the active project
    Then at least 1 Fusion cutter is imported, the project tool count increases, and the Project Tool Inspector renders

  @gui
  Scenario: Undoing a Tool Library project embed restores the prior project tool count
    Given an open desktop workspace
    And a cutter has been embedded into the active project from the Tool Library dialog
    When I invoke undo
    Then the active project tool count returns to its pre-embed count

  @gui
  Scenario: Machine Manager keeps built-in profiles read-only while cloning, editing, and deleting a custom machine profile
    Given an open desktop workspace
    And a built-in read-only machine profile
    When I open the Machine Manager dialog and clone, edit, and delete a custom machine profile
    Then the Machine Manager dialog stays within 1 px drift across 10 frames, blocks deleting the built-in profile, and deletes the custom clone

  @gui
  Scenario: Post-Processor Profile dialog keeps built-in profiles read-only while cloning, editing, and deleting a custom profile
    Given an open desktop workspace
    And a built-in read-only post-processor profile
    When I open the Post-Processor Profile dialog and clone, edit, and delete a custom post-processor profile
    Then the Post-Processor Profile dialog stays within 1 px drift across 10 frames, blocks deleting the built-in profile, and deletes the custom clone

  @gui
  Scenario: Application Settings dialog renders all sections and toggles theme, display units, and startup preferences
    Given an open desktop workspace
    When I open the Application Settings dialog and switch theme, display units, and startup preferences
    Then the Application Settings dialog stays within 1 px drift across 10 frames, switches theme and units, and renders MCP controls

  @gui
  Scenario: Project Properties dialog updates the project name and workpiece material
    Given an open desktop workspace
    When I open the Project Properties dialog and update the project name and workpiece material
    Then the Project Properties dialog stays within 1 px drift across 10 frames and saves the updated project name and material

  @gui
  Scenario Outline: Applying the <wizard> workholding wizard dialog stays stable and populates setup geometry
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I open and apply the <wizard> workholding wizard dialog
    Then the <wizard> wizard dialog stays within 1 px drift across 10 frames and applies its <wizard> setup geometry

    Examples:
      | wizard        |
      | flip-jig      |
      | fixture-plate |
      | soft-jaw      |

  @gui
  Scenario Outline: Opening the <format> import dialog with a corrupt file reports an import error
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I open the <format> import dialog with a corrupt <format> file
    Then the <format> import dialog reports an error for the corrupt <format> payload

    Examples:
      | format |
      | mesh   |
      | vector |

  @gui
  Scenario Outline: Opening the <format> import dialog with a valid file imports geometry with stable modal layout
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I open the <format> import dialog and import a valid <format> file
    Then the <format> import dialog stays within 1 px drift across 10 frames and imports the valid <format> payload

    Examples:
      | format |
      | mesh   |
      | vector |

  @gui
  Scenario: Authoring snapped 2D sketch entities in the Sketch Inspector aligns rectangle dimensions to the 5 mm grid
    Given an open desktop workspace
    And an open project with sketch in the Project Browser
    When I author 6 snapped 2D entities in the Sketch Inspector on a 5 mm grid
    Then the sketch gains 6 entities with grid-aligned dimensions and renders the Sketch Inspector with 0 exotic glyphs

  @gui
  Scenario: Renaming a sketch entity in the Sketch Inspector persists the updated entity label
    Given an open desktop workspace
    And an open project with sketch in the Project Browser
    When I rename the first sketch entity in the Sketch Inspector
    Then the first sketch entity name updates to the edited label

  @gui
  Scenario: Toggling construction geometry on a sketch entity in the Sketch Inspector marks it as construction
    Given an open desktop workspace
    And an open project with sketch in the Project Browser
    When I toggle construction geometry on the first sketch entity in the Sketch Inspector
    Then the first sketch entity is marked as construction geometry
