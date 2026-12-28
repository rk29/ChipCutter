@setups @workholding @fixture-plate
Feature: Modular Fixture Plates, Dowel-Pin Flips, and Probed-Pin WCS
  As a CNC Machinist
  I want to mount workpieces on metric or imperial modular fixture plates with grid-snapped dowel pins and low-profile clamps, run a vise-to-fixture-plate dowel flip workflow, and reference probed dowel-pin datums in my setup and G-code headers
  So that two-sided parts stay accurately registered across 180-degree flips without fixture crashes or manual coordinate math

  Scenario: Valid grid-snapped dowel pins and clamps pass fixture-plate slot validation
    Given a 3-axis setup with fixture-plate-box stock
    When I add fixture-plate-with-pins-and-clamps to the setup
    Then valid grid-snapped pins and clamps pass fixture-plate slot validation

  Scenario Outline: Misplaced modular fixture plate hardware is rejected on incompatible hole types
    Given a 3-axis setup with fixture-plate-box stock
    And fixture-plate-with-pins-and-clamps mounted on the setup
    When I attempt to place a <misplaced_hardware> on the fixture plate
    Then the misplaced <misplaced_hardware> placement is rejected

    Examples:
      | misplaced_hardware         |
      | dowel-pin-on-threaded-hole |
      | clamp-on-reamed-hole       |

  Scenario: Cutting passes on a modular fixture plate avoid mounted pins and clamps without collisions
    Given a 3-axis setup with fixture-plate-box stock
    And fixture-plate-with-pins-and-clamps mounted on the setup
    When I generate toolpaths for the setup
    And I run stock simulation
    Then generated cutting passes stay clear of setup fixtures
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Vise-to-fixture-plate dowel flip wizard validates with zero errors and aligns pins, clamps, facing, and tabs
    Given a 3-axis setup with fixture-plate-flip-box stock
    When I run the vise-to-fixture-plate-dowel-flip wizard
    And I validate the project
    Then project validation reports zero-errors
    And the wizard aligns grid-spaced dowel pins and clamps across the 180-degree flip
    And the wizard prepares vise dowel pre-boring, localized Setup 1 facing, and perimeter holding tabs

  Scenario: Vise-to-fixture-plate dowel flip workflow simulates all three setups with 180-degree stock carryover
    Given a 3-axis setup with fixture-plate-flip-box stock
    And the vise-to-fixture-plate-dowel-flip wizard has been executed
    And stock simulation targets all setups
    When I generate toolpaths for the setup
    And I run stock simulation
    Then all three setups simulate with 180-degree stock carryover from Setup 1 to Setup 2
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario Outline: Probed dowel-pin WCS origin and GRBL-safe setup-sheet G-code header callouts for each Z datum
    Given a setup with a 3D part model mounted on a modular fixture plate with a named reference dowel pin
    And the setup WCS is anchored to the reference dowel pin with a <z_datum> top Z datum
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then the resolved WCS places the reference dowel pin at XY zero with shifted part coordinates for <z_datum> top Z datum
    And the posted G-code includes GRBL-safe setup-sheet datum callouts for <z_datum> top Z datum
    And the posted G-code emits shifted toolpath coordinates matching the probed pin datum

    Examples:
      | z_datum |
      | stock   |
      | plate   |

  Scenario Outline: Part-center WCS reports exact pin-to-origin XY offset and opt-in probe macro header across post-processors
    Given a setup with a 3D part model mounted on a modular fixture plate with a named reference dowel pin
    And the setup WCS remains at stock center with the opt-in probe macro header enabled
    When I generate toolpaths for the setup
    And I post <dialect> G-code for the setup
    Then setup inspection reports the exact XY offset from the probed reference pin to the work coordinate system origin and part center
    And posted <dialect> G-code headers report the pin-to-origin XY offset and opt-in probe macro

    Examples:
      | dialect  |
      | grbl     |
      | linuxcnc |
