@automation
Feature: Command-Line Setup Stock, Work Coordinate Systems, Model Poses, Operations, and Workholding
  As a CNC Machinist
  I want to configure setup stock shapes, work coordinate origins and alignments, rotary kinematics, model poses, operations, and workholding fixtures or wizards from the command-line
  So that multi-setup 3-axis and 4-axis jobs can be scripted end-to-end with explicit persistence checks

  Scenario Outline: Command-line setup stock mode <mode> persists its configured geometry
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I configure <mode> stock on the setup via the command-line
    Then the reloaded project persists <mode> stock and the command-line JSON echoes the setup ID

    Examples:
      | mode              |
      | relative-box      |
      | fixed-box         |
      | relative-cylinder |
      | fixed-cylinder    |

  Scenario: Command-line setup work coordinate system configures slot, datum pin, and alignment
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I probe a fixture datum pin for the setup work coordinate system via the command-line
    And I align the setup work coordinate system to a model face via the command-line
    Then the command-line setup WCS JSON reports a probed datum pin
    And the command-line setup WCS alignment persists in the reloaded project

  Scenario: Command-line setup stock carryover links a downstream setup to an upstream setup
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a secondary carryover setup exists in the project
    When I apply setup configuration link-carryover via the command-line
    Then the reloaded project persists setup configuration link-carryover

  Scenario: Command-line setup stock carryover clears an existing upstream link
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a secondary carryover setup linked to setup 0 carryover exists in the project
    When I apply setup configuration clear-carryover via the command-line
    Then the reloaded project persists setup configuration clear-carryover

  Scenario: Command-line setup configuration rejects invalid stock modes and work coordinate options
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I submit invalid setup command-line parameters
    Then every invalid setup command-line request exits non-zero with a diagnostic message

  Scenario: Command-line setup set-rotary enables indexed 4th-axis kinematics
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I apply setup configuration enable-indexed-rotary via the command-line
    Then the reloaded project persists setup configuration enable-indexed-rotary

  Scenario: Command-line setup set-rotary disables active rotary kinematics
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And setup 0 has indexed rotary kinematics enabled
    When I apply setup configuration disable-rotary via the command-line
    Then the reloaded project persists setup configuration disable-rotary

  Scenario: Command-line setup set-post overrides the setup post-processor profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I apply setup configuration set-post-grbl via the command-line
    Then the reloaded project persists setup configuration set-post-grbl

  Scenario: Command-line setup set-target-bodies restricts a setup to specific body indices
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I apply setup configuration restrict-target-bodies via the command-line
    Then the reloaded project persists setup configuration restrict-target-bodies

  Scenario: Command-line setup set-target-bodies clears target body filtering back to all
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And setup 0 restricts target bodies to index 0
    When I apply setup configuration clear-target-bodies via the command-line
    Then the reloaded project persists setup configuration clear-target-bodies

  Scenario Outline: Command-line model transforms persist at <scope> scope
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I apply command-line model transforms at <scope> scope
    Then the reloaded project persists the <scope> transform with non-empty command-line output

    Examples:
      | scope          |
      | project-model  |
      | setup-pose     |
      | part-placement |

  Scenario: Command-line setup-pose transform rejects non-rigid scaling and mirroring
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit invalid non-rigid-transform command-line parameters
    Then every invalid non-rigid-transform command-line request exits non-zero with a diagnostic message

  Scenario Outline: Command-line op add creates a <family> operation
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I add a <family> operation via the command-line
    Then the reloaded project contains the added <family> operation

    Examples:
      | family            |
      | 2d-milling        |
      | 3d-surfacing      |
      | specialty-cutting |
      | rotary-indexing   |

  Scenario Outline: Command-line op edit persists overrides for a <family> operation
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a <family> operation has been added to setup 0 via the command-line
    When I edit the <family> operation via the command-line
    Then the command-line operation JSON confirms the persisted <family> operation ID

    Examples:
      | family            |
      | 2d-milling        |
      | 3d-surfacing      |
      | specialty-cutting |
      | rotary-indexing   |

  Scenario: Command-line operation geometry selection binds CAD faces, edges, holes, and sketches
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I bind CAD geometry and a 2D sketch region to command-line operations
    Then the command-line operation selection outputs exit zero
    And the reloaded project persists the bound operation geometry

  Scenario: Command-line op suppress marks a setup operation suppressed
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a primary facing operation exists in setup 0
    When I run operation lifecycle suppress on setup 0 via the command-line
    Then setup 0 persists operation lifecycle suppress

  Scenario: Command-line op duplicate clones an existing setup operation
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a primary facing operation exists in setup 0
    When I run operation lifecycle duplicate on setup 0 via the command-line
    Then setup 0 persists operation lifecycle duplicate

  Scenario: Command-line op reorder moves a setup operation to index 0
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And setup 0 contains primary and secondary facing operations
    When I run operation lifecycle reorder-first on setup 0 via the command-line
    Then setup 0 persists operation lifecycle reorder-first

  Scenario: Command-line op remove deletes an existing setup operation
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And setup 0 contains primary and secondary facing operations
    When I run operation lifecycle remove on setup 0 via the command-line
    Then setup 0 persists operation lifecycle remove

  Scenario: Command-line operation commands reject unknown strategies and invalid parameters
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I submit invalid operation command-line parameters
    Then every invalid operation command-line request exits non-zero with a diagnostic message

  Scenario Outline: Command-line parametric workholding adds a <fixture> fixture
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I add a parametric <fixture> fixture via the command-line
    Then the setup workholding list includes the added <fixture> fixture ID

    Examples:
      | fixture    |
      | vise       |
      | clamp      |
      | spoilboard |
      | vblock     |
      | parallels  |
      | block-123  |
      | rotary     |

  Scenario Outline: Command-line parametric workholding removes an existing <fixture> fixture
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a parametric <fixture> fixture has been added via the command-line
    When I remove the parametric <fixture> fixture via the command-line
    Then the setup workholding list has 0 fixtures

    Examples:
      | fixture    |
      | vise       |
      | clamp      |
      | spoilboard |
      | vblock     |
      | parallels  |
      | block-123  |
      | rotary     |

  Scenario: Command-line modular fixture plate snaps dowel pins and bolt-down clamps
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I add a modular fixture plate with snapped dowel pin and clamp via the command-line
    Then the command-line workholding JSON reports a fixture ID, pin ID, and clamp ID

  Scenario Outline: Command-line workholding <wizard> wizard generates multi-setup tooling
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run the command-line <wizard> workholding wizard
    Then the command-line <wizard> wizard JSON confirms generated multi-setup outputs

    Examples:
      | wizard     |
      | flip-jig   |
      | plate-flip |
      | soft-jaws  |

  Scenario: Command-line workholding rejects invalid fixture presets and parameters
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit invalid workholding command-line parameters
    Then every invalid workholding command-line request exits non-zero with a diagnostic message
