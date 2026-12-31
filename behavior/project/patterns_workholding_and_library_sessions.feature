@project @patterns @libraries @workholding
Feature: Part patterns, workholding plans, associative CAD reload, and library sessions
  As a CNC machinist
  I want part arrays, material auto-presets, fixture plate plans, associative CAD reloads, and tool/machine library cloning to persist validated state
  So that multi-part setups and shop libraries stay consistent across revisions

  Scenario Outline: Project command workflow applies <case> to the active setup
    Given a project command workflow prepared for <case>
    When I execute the project command workflow for <case>
    Then the project command workflow result satisfies <case>

    Examples:
      | case                             |
      | rectangular-and-polar-patterns   |
      | mirror-part-pattern              |
      | material-presets-and-tool-swap   |
      | fixture-plate-workflow-plan      |
      | associative-cad-reload-rebind    |

  Scenario Outline: Library session and multibody CAD workflow completes <case>
    Given a library session or geometry kernel case for <case>
    When I execute the library session or geometry kernel case for <case>
    Then the library session or geometry kernel result satisfies <case>

    Examples:
      | case                             |
      | tool-library-clone-and-preset    |
      | machine-library-clone-and-tools  |
      | rich-fusion-specialty-cutters    |
      | multibody-topology-subset        |
      | concave-notched-step-earcut      |
