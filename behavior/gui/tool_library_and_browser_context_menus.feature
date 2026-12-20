@gui @inspector
Feature: Tool Library Cutter Geometry Profiles, Material Presets, and Project Browser Context Menus
  As a CNC Machinist
  I want to browse and edit every cutter geometry profile and material cutting preset in the Tool Library dialog and invoke Project Browser right-click context menus across setups, operations, sketches, models, fixtures, keep-outs, and tools
  So that managing tooling and organizing CAM hierarchies in the desktop workspace is fast, safe, and reversible

  Scenario: Creating a custom cutter and cycling all 10 cutter profiles updates geometry controls and 2D schematics with stable layout
    Given an open desktop workspace
    When I create a custom cutter and cycle all 10 cutter profiles in the Tool Library dialog
    Then the Tool Library dialog stays within 1 px drift across 10 frames
    And the custom cutter switches to inch units, CCW spindle direction, and all 10 profiles

  Scenario: Creating all 3 undercut starter templates and expanding detail cards populates the Tool Library
    Given an open desktop workspace
    When I create all 3 undercut starter templates and expand detail sections in the Tool Library dialog
    Then the Tool Library dialog stays within 1 px drift across 10 frames
    And all 3 undercut starter templates are created in the Tool Library

  Scenario Outline: Switching the Tool Library scope filter to <scope> activates the scope pill
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    When I switch the Tool Library scope filter to <scope>
    Then the Tool Library activates the <scope> scope filter pill

    Examples:
      | scope           |
      | preferred-tools |
      | custom-tools    |
      | all-tools       |

  Scenario: Entering an unmatched Tool Library search query displays empty search results
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    When I enter an unmatched search query in the Tool Library dialog
    Then the Tool Library dialog stays within 1 px drift across 10 frames
    And the Tool Library displays the No matching tools state

  Scenario: Clearing an unmatched Tool Library search filter empties the search query
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    And an unmatched search query is active in the Tool Library dialog
    When I click Clear filter in the Tool Library dialog
    Then the Tool Library search query is empty

  Scenario: Switching the active machine in the Tool Library dialog updates the machine scope
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    When I switch the active machine in the Tool Library dialog
    Then the active machine changes to the selected profile

  Scenario: Cloning a built-in cutter to My Tools increments global tool count
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    When I clone a built-in cutter to My Tools in the Tool Library dialog
    Then the Tool Library dialog stays within 1 px drift across 10 frames
    And the global tool count increases by 1 in the Tool Library

  Scenario: Duplicating a custom cutter in the Tool Library dialog appends a copy
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    And a built-in cutter has been cloned to My Tools in the Tool Library dialog
    When I duplicate the selected custom cutter in the Tool Library dialog
    Then the global tool count increases by 1 in the Tool Library

  Scenario: Adding, generating, and editing material presets updates the selected custom cutter
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    And a built-in cutter has been cloned to My Tools in the Tool Library dialog
    When I add, generate, and edit material presets in the Tool Library dialog
    Then the selected cutter gains at least 2 material presets
    And the active material preset has Mist coolant and Optimal Load enabled

  Scenario: Deleting a material preset from a custom cutter removes it
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    And a custom cutter with generated material presets is selected in the Tool Library dialog
    When I delete the active material preset in the Tool Library dialog
    Then the selected cutter preset count decreases by 1

  Scenario: Canceling deletion of an in-use custom cutter keeps it in the global Tool Library
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    And a cloned custom cutter is synced and referenced by the active operation
    When I request Delete Tool and choose Cancel in the Tool Library dialog
    Then the Tool Library displays the in-use cutter confirmation prompt
    And the in-use custom cutter remains in the global tool library

  Scenario: Confirming deletion of an in-use custom cutter removes it globally while keeping the project copy
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    And a cloned custom cutter is synced and referenced by the active operation
    When I request Delete Tool and choose Confirm Delete Tool in the Tool Library dialog
    Then the in-use custom cutter is absent from the global tool library
    And the embedded project copy of the custom cutter is retained

  Scenario Outline: Invoking Project Browser context menu actions on the <category> node updates project state
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    When I invoke Project Browser context menu actions on the <category> node
    Then the <category> Project Browser context menu updates project state with 0 exotic glyphs

    Examples:
      | category      |
      | project-root  |
      | model         |
      | sketch-entity |
      | sketch        |
      | keepout       |
      | tools         |

  Scenario: Deleting a sketch entity via the Project Browser context menu removes it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    When I delete HoleCircB via the Project Browser context menu
    Then the active sketch entity count decreases by 1

  Scenario: Showing a hidden sketch via the Project Browser context menu makes it visible
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And LayoutSketchA is hidden via the Project Browser context menu
    When I show LayoutSketchA via the Project Browser context menu
    Then LayoutSketchA is currently visible

  Scenario: Deleting a duplicated sketch via the Project Browser context menu removes it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And LayoutSketchA has been duplicated via the Project Browser context menu
    When I delete the duplicated sketch via the Project Browser context menu
    Then the project sketch count decreases by 1

  Scenario: Unsuppressing a suppressed keep-out via the Project Browser context menu re-enables it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And ClampKeepOutA is suppressed via the Project Browser context menu
    When I unsuppress ClampKeepOutA via the Project Browser context menu
    Then ClampKeepOutA is currently unsuppressed

  Scenario: Deleting a duplicated keep-out via the Project Browser context menu removes it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And ClampKeepOutA has been duplicated via the Project Browser context menu
    When I delete the duplicated keep-out via the Project Browser context menu
    Then the project keep-out count decreases by 1

  Scenario Outline: Invoking Project Browser context menu actions on the <category> hierarchy updates setups, operations, and fixtures
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    When I invoke Project Browser context menu actions on the <category> hierarchy
    Then the <category> Project Browser context menu applies every action with 0 exotic glyphs

    Examples:
      | category       |
      | setups-and-add |
      | operation      |
      | fixture        |

  Scenario: Deleting a duplicated setup via the Project Browser context menu removes it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And SetupAlpha has been duplicated via the Project Browser context menu
    When I delete the duplicated setup via the Project Browser context menu
    Then the project setup count decreases by 1

  Scenario: Showing and unsuppressing an operation via the Project Browser context menu re-enables it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And FaceOpAlpha is hidden and suppressed via the Project Browser context menu
    When I show path and unsuppress FaceOpAlpha via the Project Browser context menu
    Then FaceOpAlpha is currently unsuppressed

  Scenario: Deleting a duplicated operation via the Project Browser context menu removes it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And FaceOpAlpha has been duplicated via the Project Browser context menu
    When I delete the duplicated operation via the Project Browser context menu
    Then the active setup operation count decreases by 1

  Scenario: Unsuppressing a fixture via the Project Browser context menu re-enables it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And ToeClampAlpha is suppressed via the Project Browser context menu
    When I unsuppress ToeClampAlpha via the Project Browser context menu
    Then ToeClampAlpha is currently enabled

  Scenario: Deleting a duplicated fixture via the Project Browser context menu removes it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And ToeClampAlpha has been duplicated via the Project Browser context menu
    When I delete the duplicated fixture via the Project Browser context menu
    Then the active setup fixture count decreases by 1

  Scenario: Undoing a Project Browser fixture deletion restores the deleted fixture
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And a duplicated fixture has been deleted via the Project Browser context menu
    When I invoke undo
    Then the deleted fixture is restored in the active setup
